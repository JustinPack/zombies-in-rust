//! Buffer snapshots for detached inventory objects. Serialized IDs never
//! enter the live inventory index, a scratch container or the preview allocator.
use super::{bad, codec, ChunkMode, Lua, Table};

fn read_table(lua:&Lua,(bytes,start,remaining):(Table,usize,usize))->mlua::Result<(Table,usize)> {
    let size=remaining.min(60_000);
    let mut data=Vec::with_capacity(size);
    for i in 0..size {
        let v=bytes.raw_get::<i32>(start+i+1)?;
        data.push(v as u8);
    }
    codec::decode_prefix(lua,&data)
}

fn write_table(_: &Lua, (value,bytes,start,remaining):(Table,Table,usize,usize))->mlua::Result<usize> {
    let data=codec::encode(&value)?;
    if data.len()>remaining {return Err(bad());}
    for (i,&v) in data.iter().enumerate() { bytes.raw_set(start+i+1,v as i8)?; }
    Ok(data.len())
}

// Legacy streams count Java UTF-16 code units, including both halves of
// supplementary characters. Dictionary and packet buffers still use UTF-8.
fn stream_read(_: &Lua, (bytes, start, units): (Table, usize, usize)) -> mlua::Result<String> {
    if units > 65_536 { return Err(bad()); }
    let mut text = Vec::with_capacity(units);
    for i in 0..units {
        let mut pair = [0; 2];
        for (j, byte) in pair.iter_mut().enumerate() {
            let n = bytes.raw_get::<i32>(start + 2 * i + j + 1)?;
            if !(-128..=255).contains(&n) { return Err(bad()); }
            *byte = n as u8;
        }
        text.push(u16::from_be_bytes(pair));
    }
    Ok(String::from_utf16_lossy(&text))
}

fn stream_write(
    _: &Lua,
    (value, header, bytes, start, remaining): (mlua::String, bool, Table, usize, usize),
) -> mlua::Result<usize> {
    let text = value.to_str()?;
    if text.len() > 3 * 65_536 { return Err(bad()); }
    let count = text.encode_utf16().count();
    let size = 2 * count + if header { 4 } else { 0 };
    if count > 65_536 || size > remaining { return Err(bad()); }
    let mut index = start;
    if header {
        for byte in (count as u32).to_be_bytes() {
            index += 1;
            bytes.raw_set(index, byte as i8)?;
        }
    }
    for unit in text.encode_utf16() {
        for byte in unit.to_be_bytes() {
            index += 1;
            bytes.raw_set(index, byte as i8)?;
        }
    }
    Ok(index)
}

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(ITEM_FRAME).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(read_table)?,lua.create_function(write_table)?))?;
    lua.load(LEGACY_STREAMS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(), lua.create_function(stream_read)?, lua.create_function(stream_write)?))
}

const LEGACY_STREAMS: &str = r#"
local api,decode,encode=...
local inputs,outputs=setmetatable({},{__mode='k'}),setmetatable({},{__mode='k'})
local reader,writer={},{}
local function handle(methods,registry,buffer)
    api.bufferRegion(buffer)
    local object=setmetatable({},{__index=methods,__metatable=false})
    registry[object]=buffer
    return object
end
function reader.new(buffer) return handle(reader,inputs,buffer) end
function writer.new(buffer)
    assert(not buffer:isReadOnly(),'read-only output stream')
    return handle(writer,outputs,buffer)
end
function reader:close() inputs[self]=false end
function writer:close() outputs[self]=false end
function reader:readChar() return assert(inputs[self],'closed input stream'):getChar() end
function reader:readInt() return assert(inputs[self],'closed input stream'):getInt() end
function writer:writeInt(n) assert(outputs[self],'closed output stream'):putInt(n) end
local function writeChars(stream,text,header)
    local buf=assert(outputs[stream],'closed output stream')
    assert(not buf:isReadOnly() and type(text)=='string','invalid stream string')
    local limit=encode(text,header,api.bufferRegion(buf))
    buf:position(limit)
end
function writer:writeChars(text) writeChars(self,text,false) end
local readUTF,writeUTF=GameWindow.ReadString,GameWindow.WriteString
function GameWindow.WriteString(output,value)
    if outputs[output]==nil then return writeUTF(output,value) end
    if value==nil then value='' end
    writeChars(output,value,true)
end
local function readChars(stream)
    local buf=assert(inputs[stream],'closed input stream')
    local cursor=api.bufferCursor(buf)
    local count=cursor:getInt()
    local bytes,start,left=api.bufferRegion(cursor)
    assert(count>=0 and count<=65536 and 2*count<=left,'invalid stream string length')
    local text=decode(bytes,start,count)
    buf:position(start+2*count)
    return text
end
function GameWindow.ReadString(input)
    if inputs[input]==nil then return readUTF(input) end
    return readChars(input)
end
-- This retired input format only advances past its type name. The
-- regular loadItem path still owns object creation and identity.
function InventoryItem.LoadFromFile(input)
    readChars(input)
    return nil
end
DataInputStream,DataOutputStream=reader,writer
"#;

const ITEM_FRAME: &str = r#"
local api,decode,encode=...
local item=api.itemMethods
local frames=setmetatable({},{__mode='k'})
function api.savedPreviewId(v) return frames[v] or v:getID() end
local function setStoredID(v,id)
    assert(api.editablePreview(v) and (id==nil or type(id)=='number' and id%1==0
        and id>=-2147483648 and id<=2147483647),'invalid stored item identity')
    frames[v]=id
end
local registry=WorldDictionary
local allocRead,allocWrite=BitHeader.allocRead,BitHeader.allocWrite
local byte,int=BitHeader.HeaderSize.Byte,BitHeader.HeaderSize.Integer
local pack,unit=Bits.packFloatUnitToByte,Bits.unpackByteToFloatUnit
local create=InventoryItemFactory.CreateItem
local function float(n)
    assert(type(n)=='number' and math.abs(n)<=3.4028234663852886e38,'invalid item number')
    return n
end
local function readText(input) return input:getUTF() end
local function text(out,s)
    assert(type(s)=='string' and #s<=32767,'invalid item string')
    GameWindow.WriteString(out,s)
end
local function writeColor(out,r,g,b,a)
    out:put(pack(r)) out:put(pack(g)) out:put(pack(b))
    if a then out:put(pack(a)) end
end
local function family(x)
    local script=x:getScriptItem()
    if not script or not x:getRegistry_id() then return end
    if ItemType.MOVEABLE and x:isItemType(ItemType.MOVEABLE) then return 'moveable' end
    if x.book then return 'literature' end
    if x.family=='clothing' or x.family=='alarmclockclothing' then return 'garment' end
    if x.family=='animal' and x:isItemType(ItemType.ANIMAL) then return 'animal' end
    if x.family=='container' and x:IsInventoryContainer() then return 'bag' end
    if x.food then return 'food' end
    local f=x.family
    if f=='normal' or f=='drainable' or f=='key' or f=='alarmclock'
        or (f=='map' and x.entries) then return f end
end
function api.supportedItemFields(x)
    return api.editablePreview(x) and family(x)~=nil
end
local function texturePath(x)
    local icon=x:getScriptItem():getIcon()
    local texture=x:getTexture()
    local path=texture and texture:getName()
    if not path or not icon or icon=='None' or icon=='default' or path=='media/inventory/Question_On.png' then return end
    local file=path:match('([^\\/]+)$') or path
    if file:gsub('%.png','')~='Item_'..icon then return path end
end
-- Only copy finished object images into the class buffer. A nested
-- serializer must never retain this cursor or overwrite another save.
local objectScratch
function item:getByteData() return self.byteData end
function item:storeInByteData(object)
    assert(api.editablePreview(self) and type(object)=='table' and type(object.save)=='function',
        'expected a detached serializable object')
    objectScratch=objectScratch or api.entityBuffer(20000)
    local staged=api.entityBuffer(objectScratch:capacity())
    object:save(staged,false)
    staged:flip()
    assert(staged:remaining()>=2 and api.editablePreview(self),'invalid object bytes')
    objectScratch:clear():put(staged):flip():position(2)
    local size=objectScratch:remaining()+8
    local saved=self.byteData
    if not saved or objectScratch.isReadOnly(saved) or objectScratch.capacity(saved)<size then saved=ByteBuffer.allocate(size) end
    objectScratch.clear(saved)
    for _,code in ipairs({87,86,69,82}) do objectScratch.put(saved,code) end
    objectScratch.putInt(saved,251)
    objectScratch.put(saved,objectScratch)
    objectScratch.flip(saved)
    self.byteData=saved
end
local function writeBase(x,out)
    local id=x:getRegistry_id()
    assert(id>=0 and id<65535,'unknown item registry')
    out:putShort((id+32768)%65536-32768)
    out:put(-1)
    out:putInt(frames[x] or x:getID())
    local first=allocWrite(byte,out)
    local uses=x:getCurrentUses()
    if uses~=1 then first:addFlags(1) out:putInt(uses) end
    if x:getCondition()~=x:getConditionMax() then
        first:addFlags(4)
        out:put(x:getCondition())
    end
    if x.visual then
        first:addFlags(8)
        assert(x.visual.save,'unbound visual')
        x.visual:save(out)
    end
    if x:isCustomColor() then
        local c=x:getColor()
        if c.r~=1 or c.g~=1 or c.b~=1 or c.a~=1 then
            first:addFlags(16)
            writeColor(out,c.r,c.g,c.b,c.a)
        end
    end
    local capacity=x.getItemCapacity and x:getItemCapacity() or x.savedCapacity
    if capacity and capacity~=-1 then first:addFlags(32) out:putFloat(float(capacity)) end
    local bits=allocWrite(int,out)
    if x:hasModData() then
        bits:addFlags(1)
        local size=encode(x:getModData(),api.bufferRegion(out))
        out:position(out:position()+size)
    end
    if x:isActivated() then bits:addFlags(2) end
    local repairs=x:getHaveBeenRepaired() or 0
    if repairs~=0 then bits:addFlags(4) out:putShort(repairs) end
    if x[19]~=nil and x[19]~=x[3] then bits:addFlags(8) text(out,x[19]) end
    if x.byteData then
        bits:addFlags(16)
        local source=api.bufferCursor(x.byteData)
        source:rewind()
        out:putInt(source:limit()) out:put(source)
    end
    if x:haveExtraItems() then
        bits:addFlags(32)
        local extras=x:getExtraItems()
        out:putInt(extras:size())
        for i=0,extras:size()-1 do
            local key=registry.getItemRegistryID(extras:get(i))
            assert(key~=-1,'unknown ingredient')
            out:putShort(key)
        end
    end
    if x:isCustomName() then bits:addFlags(64) end
    if x.isCustomWeight and x:isCustomWeight() or x.savedCustomWeight then
        bits:addFlags(128)
        out:putFloat(float(x:getActualWeight()))
    end
    if x:getKeyId()~=-1 then bits:addFlags(256) out:putInt(x:getKeyId()) end
    local r=x.getColorRed and x:getColorRed() or x.savedRed or 1
    local g=x.getColorGreen and x:getColorGreen() or x.savedGreen or 1
    local b=x.getColorBlue and x:getColorBlue() or x.savedBlue or 1
    if r~=1 or g~=1 or b~=1 then bits:addFlags(2048) writeColor(out,r,g,b) end
    if x:getWorker() then bits:addFlags(4096) text(out,x:getWorker()) end
    local wet=x:getWetCooldown()
    if wet and wet~=-1 then bits:addFlags(8192) out:putFloat(float(wet)) end
    if x:isFavorite() then bits:addFlags(16384) end
    if x:getStashMap() then bits:addFlags(32768) text(out,x:getStashMap()) end
    if x:isInfected() then bits:addFlags(65536) end
    if x:getAttachedSlot()~=-1 then bits:addFlags(262144) out:putInt(x:getAttachedSlot()) end
    if x:getAttachedSlotType() then bits:addFlags(524288) text(out,x:getAttachedSlotType()) end
    if x:getAttachedToModel() then bits:addFlags(1048576) text(out,x:getAttachedToModel()) end
    local max=x.getMaxCapacity and x:getMaxCapacity() or x.savedMaxCapacity
    if max and max~=-1 then bits:addFlags(2097152) out:putInt(max) end
    local media=x.getRecordedMediaIndex and x:getRecordedMediaIndex() or x.clipIndex
    if media and media>=0 then bits:addFlags(4194304) out:putShort(media) end
    if x:getWorldScale()~=1 then bits:addFlags(16777216) out:putFloat(x:getWorldScale()) end
    if x:isInitialised() then bits:addFlags(33554432) end
    if x:requiresEntitySave() then bits:addFlags(67108864) x:saveEntity(out) end
    if x.animalTracks then bits:addFlags(134217728) api.writeAnimalTracks(x.animalTracks,out) end
    local path=texturePath(x)
    if path then bits:addFlags(268435456) text(out,path) end
    if (x.modelIndex or -1)>=0 then bits:addFlags(536870912) out:putInt(x.modelIndex) end
    local rx,ry,rz=x:getWorldXRotation(),x:getWorldYRotation(),x:getWorldZRotation()
    if rx~=0 or ry~=0 or rz~=-1 then
        bits:addFlags(1073741824)
        out:putFloat(rx) out:putFloat(ry) out:putFloat(rz)
    end
    if bits:equals(0) then out:position(bits:getStartPosition())
    else first:addFlags(64) bits:write() end
    first:write()
    bits:release() first:release()
end
local function writeBook(x,out)
    local h=allocWrite(BitHeader.HeaderSize.Short,out)
    local book=x.book
    local count,read=book.NumberOfPages or -1,book.AlreadyReadPages or 0
    local emit=out.put
    if count~=-1 then
        h:addFlags(1)
        if count>=32767 then h:addFlags(4) emit=out.putInt
        elseif count>=127 then h:addFlags(2) emit=out.putShort end
        emit(out,count)
    end
    if read~=0 then h:addFlags(8) emit(out,read) end
    if book.writable then h:addFlags(16) end
    local map=book.pageMap
    local n=map and map:size() or #book.notes
    if n>0 then
        h:addFlags(32)
        out:putInt(n)
        if map then
            local it=map:values():iterator()
            while it:hasNext() do text(out,it:next()) end
        else for _,page in ipairs(book.notes) do text(out,page) end end
    end
    if book.LockedBy then h:addFlags(64) text(out,book.LockedBy) end
    local entries=book.recipeList
    local total=entries and entries:size() or book.recipes and #book.recipes
    if total then
        assert(total<=32767,'oversized recipe list')
        h:addFlags(128)
        out:putShort(total)
        for i=1,total do text(out,entries and entries:get(i-1) or book.recipes[i]) end
    end
    h:write() h:release()
end
local function readBook(b,version)
    local wide=version>=226
    local mask=wide and b:getShort(b:position()) or b:get(b:position())
    assert(mask>=0 and mask<=255,'invalid book flags')
    local h=allocRead(wide and BitHeader.HeaderSize.Short or byte,b)
    local count,read=-1,0
    local get=b.get
    assert(not (h:hasFlags(2) and h:hasFlags(4)),'conflicting page widths')
    if h:hasFlags(1) then
        if h:hasFlags(2) then get=b.getShort elseif h:hasFlags(4) then get=b.getInt end
        count=get(b)
    end
    if h:hasFlags(8) then read=get(b) end
    local writable=h:hasFlags(16)
    local notes,owner,recipes={}
    local function strings(n)
        assert(n>=0 and n*2<=b:remaining(),'invalid string count')
        local rows={}
        for i=1,n do rows[i]=readText(b) end
        return rows
    end
    if h:hasFlags(32) then notes=strings(b:getInt()) end
    if h:hasFlags(64) then owner=readText(b) end
    if wide and h:hasFlags(128) then recipes=strings(b:getShort()) end
    h:release()
    return function(x)
        local book=x.book
        book.NumberOfPages,book.AlreadyReadPages=count,read
        book.writable,book.LockedBy=writable,owner
        book.notes,book.pageMap=notes,nil
        book.recipes,book.recipeList=recipes,nil
    end
end
-- tools/food_fields.py pairs both reference layouts before emitting these
-- selectors. Write and read use the same ordered flags and raw values.
local headerFields={
    {2,'HungChange','f',0},
    {4,'BaseHunger','f',0},
    {8,'UnhappyChangeUnmodified','f',0},
    {16,'BoredomChangeUnmodified','f',0},
    {32,'ThirstChangeUnmodified','f',0},
}
local bitsFields={
    {1,'Heat','f',1},
    {2,'cookMinute','i',0},
    {4,'cookTime','f',0},
    {8,'cooked','b',false},
    {16,'burnt','b',false},
    {32,'cookable','b',false},
    {64,'dangerous','b',false},
    {128,'detection','c',-1},
    {256,'spices','list',nil},
    {512,'poisonPower','c',0},
    {1024,'chef','text',nil},
    {2048,'OffAge','i',1000000000},
    {4096,'OffAgeMax','i',1000000000},
    {8192,'painReduction','f',0},
    {16384,'fluReduction','i',0},
    {32768,'foodSicknessChange','i',0},
    {65536,'poison','b',false},
    {131072,'useForPoison','s',0},
    {262144,'progress','f',0},
    {524288,'frozen','b',false},
    {1048576,'lastFrozenUpdate','f',0},
    {2097152,'rottenTime','f',0},
    {4194304,'compostTime','f',0},
    {8388608,'microwaved','b',false},
    {16777216,'FatigueChange','f',0},
    {33554432,'EnduranceChangeUnmodified','f',0},
    {67108864,'milkQty','milk',0},
    {134217728,'fertilized','genome',false},
    {268435456,'StressChangeUnmodified','f',0},
}
local macros={'Calories','Proteins','Lipids','Carbohydrates'}
local function writeFoodFields(layout,x,out,header)
    local f=x.food
    for _,row in ipairs(layout) do
        local bit,key,code,default=unpack(row)
        local v=f[key]
        if key=='lastFrozenUpdate' then v=x.lastFrozenUpdate end
        if v~=nil and v~=default and (code~='milk' or v>0) then
            header:addFlags(bit)
            if code=='f' then out:putFloat(float(v))
            elseif code=='i' then out:putInt(v)
            elseif code=='c' then out:put(v)
            elseif code=='s' then out:putShort(v)
            elseif code=='text' then text(out,v)
            elseif code=='list' then
                local count=v:size()
                assert(count<=127,'oversized spice list')
                out:put(count)
                for i=0,count-1 do text(out,v:get(i)) end
            elseif code=='milk' then out:putInt(v) text(out,f.milkType or '')
            elseif code=='genome' then api.writeEgg(x,out)
            else assert(code=='b' and v==true,'unsupported food extension') end
        end
    end
end
local function writeFood(x,out)
    local f=x.food
    out:putFloat(float(f.Age)) out:putFloat(float(f.LastAged))
    local h=allocWrite(byte,out)
    for _,key in ipairs(macros) do
        if (f[key] or 0)~=0 then
            h:addFlags(1)
            for _,name in ipairs(macros) do out:putFloat(float(f[name] or 0)) end
            break
        end
    end
    writeFoodFields(headerFields,x,out,h)
    local extended=allocWrite(int,out)
    writeFoodFields(bitsFields,x,out,extended)
    if extended:equals(0) then out:position(extended:getStartPosition())
    else h:addFlags(64) extended:write() end
    h:write()
    h:release() extended:release()
end
local function readFoodFields(layout,p,b,h)
    for _,row in ipairs(layout) do
        local bit,key,code,default=unpack(row)
        local v=default
        if h and h:hasFlags(bit) then
            if code=='b' then v=true
            elseif code=='f' then v=float(b:getFloat())
            elseif code=='i' then v=b:getInt()
            elseif code=='s' then v=b:getShort()
            elseif code=='c' then v=b:get()
            elseif code=='text' then v=readText(b)
            elseif code=='list' then
                local n=b:get()
                assert(n>=0,'invalid spice count')
                v=ArrayList.new()
                for i=1,n do v:add(readText(b)) end
            elseif code=='milk' then v=b:getInt() p.milkType=readText(b)
            elseif code=='genome' then v=true api.readEgg(p,b)
            else error('unsupported food extension') end
        end
        p[key]=v
    end
end
local function readFood(b)
    local p={Age=float(b:getFloat()),LastAged=float(b:getFloat())}
    if p.LastAged==-1 then p.LastAged=getGameTime():getWorldAgeHours() end
    assert(b:get(b:position())>=0,'invalid food flags')
    local h=allocRead(byte,b)
    local hasNutrients=h:hasFlags(1)
    for _,key in ipairs(macros) do p[key]=hasNutrients and float(b:getFloat()) or 0 end
    readFoodFields(headerFields,p,b,h)
    local bits
    if h:hasFlags(64) then
        local mask=b:getInt(b:position())
        assert(mask>=0 and mask<536870912,'unsupported food flags')
        bits=allocRead(int,b)
    end
    readFoodFields(bitsFields,p,b,bits)
    if bits then bits:release() end
    h:release()
    return function(x)
        local f=x.food
        f.Age,f.LastAged=p.Age,p.LastAged
        for _,key in ipairs(macros) do f[key]=p[key] end
        for _,row in ipairs(headerFields) do f[row[2]]=p[row[2]] end
        for _,row in ipairs(bitsFields) do f[row[2]]=p[row[2]] end
        f.milkType,x.lastFrozenUpdate=p.milkType,p.lastFrozenUpdate
        f.timeToHatch,f.fertilizedTime=p.timeToHatch,p.fertilizedTime
        f.animalHatch,f.animalHatchBreed=p.animalHatch,p.animalHatchBreed
        x.eggGenome,x.motherId=p.eggGenome,p.motherId
        f.lastEggTimeCheck=0
        f.EndChange=f.EnduranceChangeUnmodified
        api.refreshFoodFrame(x)
    end
end
local writeContainer,readContainer
local function rootContext() return {depth=0,budget={remaining=4096}} end
local function descend(context)
    assert(context.depth<16,'nested inventory limit')
    return {depth=context.depth+1,budget=context.budget}
end
local function charge(context,count)
    context.budget.remaining=context.budget.remaining-count
    assert(context.budget.remaining>=0,'expanded inventory exceeds item limit')
end
local function saveItem(self,out,net,context)
    local kind=assert(family(self),'unsupported item payload')
    assert(api.editablePreview(self) and not out:isReadOnly(),'detached inventory required')
    writeBase(self,out)
    if kind=='key' then
        out:putInt(self:getKeyId()) out:put(self:getNumberOfKey())
    elseif kind=='alarmclock' then
        out:putInt(self.alarmHour) out:putInt(self.alarmMinute)
        out:put(self.enabled and 1 or 0)
        out:putFloat(self.ringSince or -1) out:putInt(self.forceDontRing or -1)
    elseif kind=='garment' then api.writeClothing(self,out)
    elseif kind=='animal' then api.writeAnimalItem(self,out,frames[self] or self:getID())
    elseif kind=='bag' then
        local pocket=api.bagPocket(self)
        out:putInt(pocket.id) out:putInt(self:getWeightReduction())
        writeContainer(pocket,out,descend(context))
    elseif kind=='food' then writeFood(self,out)
    elseif kind=='literature' then writeBook(self,out)
    elseif kind=='map' then api.writeMapItem(self,out)
    elseif kind=='moveable' then api.writeMoveable(self,out) end
end
function item:save(out,net) return saveItem(self,out,net,rootContext()) end
local function saveSized(self,out,net,context)
    local start=out:position()
    out:putInt(0)
    saveItem(self,out,net,context)
    local finish=out:position()
    out:position(start)
    out:putInt(finish-start-4)
    out:position(finish)
end
function item:saveWithSize(out,net) return saveSized(self,out,net,rootContext()) end
-- Private inventory mirrors use sized item records. Identity remains
-- the live VM handle, even when a save image supplies a positive ID.
do
    local serial,identities=0,setmetatable({},{__mode='k'})
    local classes={normal='ComboItem',key='Key',alarmclock='AlarmClock',drainable='DrainableComboItem',
        clothing='Clothing',alarmclockclothing='AlarmClockClothing',moveable='Moveable',map='MapItem',
        food='Food',literature='Literature',container='InventoryContainer',animal='AnimalInventoryItem',radio='Radio'}
    function item:toString()
        local n=identities[self]
        if not n then serial=serial+1 n=serial identities[self]=n end
        local class=classes[self.family]
        return (self:getFullType() or 'null')..':'..
            (class and 'zombie.inventory.types.'..class or 'zombie.inventory.InventoryItem')..'@'..string.format('%x',n)
    end
    local pending=setmetatable({},{__mode='k'})
    local function context(v)
        if not api.editablePreview(v) then return end
        local floor=v:getWorldItem()
        local current=v:getContainer()
        if floor and not current and floor:getItem()==v and api.scratchSquare(floor:getSquare()) then
            return floor:getSquare(),floor,false,true
        end
        if floor or not current then return end
        local outer=v:getOutermostContainer()
        if not outer then return end
        for depth=1,16 do
            if not api.isScratchContainer(current) or not current:getItems():contains(v) then return end
            if current==outer then
                local player=current:getParent()
                if api.isPreviewPlayer(player) and player:getInventory()==current then return player,current,true end
                local sq=current:getSquare()
                if sq and api.scratchSquare(sq) then return sq,current,false end
                return
            end
            v=current:getContainingItem()
            if not api.editablePreview(v) or v:getInventory()~=current or v:getWorldItem() then return end
            current=v:getContainer()
        end
    end
    local function capture(v)
        local owner,root,fields,floor=context(v)
        local stats=floor or v.food~=nil or fields and v.drain~=nil
        if not owner or not fields and not stats then return end
        local b=api.itemBuffer()
        v:saveWithSize(b,true)
        b:flip()
        local row={buffer=b,fields=fields,stats=stats==true}
        -- Weak owner references avoid retaining items through container cycles.
        row.targets=setmetatable({owner,root,v:getContainer()},{__mode='v'})
        pending[v]=row
        return b:asReadOnlyBuffer(),fields,row.stats
    end
    function item:getLastFieldSync()
        local row=pending[self]
        if not row then return end
        local owner,root=context(self)
        if not owner or owner~=row.targets[1] or root~=row.targets[2] or self:getContainer()~=row.targets[3] then
            pending[self]=nil
            return
        end
        return row.buffer:asReadOnlyBuffer(),row.fields,row.stats
    end
    function item:syncItemFields()
        pending[self]=nil
        local ok,record,fields,stats=api.protectedCall(capture,self)
    if ok then
        if fields and api.syncPreviewFields then
            local owner=context(self)
            api.syncPreviewFields(owner,self)
        end
        if stats and self:getWorldItem() and GameServer.sendItemStats then GameServer.sendItemStats(self) end
        return record,fields,stats
    end
    end
    function item:checkSyncItemFields(sync)
        if sync then return self:syncItemFields() end
    end
    function api.syncFloorFood(v)
        if v.food and api.editablePreview(v) then return v:syncItemFields() end
    end
end
local function color(input) return unit(input:get()) end
local function readFields(p,x,b,v)
    assert(b:getInt(b:position())>=0,'invalid extended item mask')
    local bits=allocRead(int,b)
    local function has(n) return bits:hasFlags(n) end
    assert(not (has(512) or has(1024) or has(131072)),'unsupported item fields')
    if has(1) then
        local data,size=decode(api.bufferRegion(b))
        b:position(b:position()+size)
        p.modData=data
    end
    p.active=has(2)
    if has(4) then p.repairs=b:getShort() end
    if has(8) then p.name=readText(b) end
    if has(16) then
        local size=b:getInt()
        assert(size>=0 and size<=b:remaining(),'invalid item byte array')
        local bytes={}
        for i=1,size do bytes[i]=b:get() end
        p.data=ByteBuffer.wrap(bytes)
    end
    if has(32) then
        local n=b:getInt()
        assert(n>=0 and n*2<=b:remaining(),'invalid ingredient list')
        p.extras=ArrayList.new()
        for i=1,n do
            local name=assert(registry.getItemTypeFromID(b:getShort()),'unknown ingredient')
            p.extras:add(name)
        end
    end
    p.customName=has(64)
    if has(128) then
        local w=float(b:getFloat())
        if w>=0 then p.weight=w end
    end
    if has(256) then p.key=b:getInt() end
    if has(2048) then
        p.red,p.green,p.blue=color(b),color(b),color(b)
        p.col=Color.new(p.red,p.green,p.blue)
    end
    if has(4096) then p.worker=readText(b) end
    if has(8192) then p.wet=float(b:getFloat()) end
    p.favorite=has(16384)
    if has(32768) then p.stash=readText(b) end
    p.infected=has(65536)
    if has(262144) then p.slot=b:getInt() end
    if has(524288) then p.slotType=readText(b) end
    if has(1048576) then p.attachment=readText(b) end
    if has(2097152) then p.maxCapacity=b:getInt() end
    if has(4194304) then p.media=b:getShort() end
    if has(8388608) then
        assert(v<232,'unexpected legacy rotation')
        p.z=b:getInt()
    end
    if has(16777216) then p.scale=float(b:getFloat()) end
    p.initialised=has(33554432)
    if has(67108864) then p.components=api.stageItemComponents(x,b,v) end
    if has(134217728) then p.animalTracks=api.readAnimalTracks(b) end
    if has(268435456) then p.texture=readText(b) end
    if has(536870912) then p.model=b:getInt() end
    if has(1073741824) then
        if v>=232 then p.x,p.y,p.z=float(b:getFloat()),float(b:getFloat()),float(b:getFloat())
        else p.y,p.x=b:getInt(),b:getInt() end
    end
    bits:release()
end
local function staged(x,b,v,context)
    local kind=assert(family(x),'unsupported item payload')
    assert(api.editablePreview(x) and not x:getContainer() and not x:getWorldItem()
        and not x:isEquipped() and not (api.previewEquipped and api.previewEquipped(x))
        and not api.inResource(x) and api.mayResetPreview(x),'busy inventory item')
    assert(v>0 and v<=251 and v%1==0,'unknown item version')
    local p={id=b:getInt(),condition=x:getConditionMax(),uses=1}
    assert(b:get(b:position())>=0,'invalid base item mask')
    local h=allocRead(byte,b)
    if h:hasFlags(1) then p.uses=v>=220 and b:getInt() or b:getShort() end
    if v<220 and h:hasFlags(2) then b:get() end
    if h:hasFlags(4) then p.condition=b:get() end
    if h:hasFlags(8) then
        p.visual=ItemVisual.new()
        p.visual:load(b,v)
    end
    if h:hasFlags(16) then p.col=Color.new(color(b),color(b),color(b),color(b)) end
    if h:hasFlags(32) then p.capacity=float(b:getFloat()) end
    if h:hasFlags(64) then readFields(p,x,b,v) end
    h:release()
    if kind=='key' then
        p.key,p.copies=b:getInt(),b:get()
    elseif kind=='alarmclock' then
        p.hour,p.minute=b:getInt(),b:getInt()
        local flag=b:get()
        local unset=p.hour==-1 and p.minute==-1 and flag==0
        assert((flag==0 or flag==1) and (unset or p.hour>=0 and p.hour<24 and p.minute>=0 and p.minute<60),'invalid clock')
        p.enabled,p.since=flag==1,float(b:getFloat())
        p.suppress=v>=205 and b:getInt() or -1
    elseif kind=='garment' then p.tail=api.readClothing(b,x,v)
    elseif kind=='animal' then p.tail=api.readAnimalItem(b,x,v,p)
    elseif kind=='bag' then
        local info={id=b:getInt(),reduction=math.min(100,math.max(0,b:getInt()))}
        p.tail=readContainer(api.bagPocket(x),b,v,descend(context),info)
    elseif kind=='food' then p.tail=readFood(b)
    elseif kind=='literature' then p.tail=readBook(b,v)
    elseif kind=='map' then p.tail=api.readMapItem(b,x)
    elseif kind=='moveable' then p.tail=api.readMoveable(b,x) end
    return p
end
local function apply(x,p)
    if p.components then p.components() end
    if x.food then x[7]=p.uses else x:setCurrentUses(p.uses) end
    x:setConditionWhileLoading(p.condition)
    x:setHaveBeenRepaired(p.repairs or 0)
    x[9],x[10],x[19]=p.favorite==true,p.active==true,p.name
    x.explicitCustomName=p.customName==true
    x.byteData,x.extraItems,x.modData=p.data,p.extras,p.modData
    x.animalTracks=p.animalTracks
    x.savedCapacity,x.savedMaxCapacity=p.capacity or -1,p.maxCapacity or -1
    if x.setItemCapacity then x:setItemCapacity(x.savedCapacity) end
    if x.setMaxCapacity then x:setMaxCapacity(x.savedMaxCapacity) end
    if x.setCustomWeight then x:setCustomWeight(p.weight~=nil)
    else x.savedCustomWeight=p.weight~=nil end
    if p.weight then
        if x.setActualWeight then x:setActualWeight(p.weight) else x[8]=p.weight end
        if x.setWeight then x:setWeight(p.weight) end
    end
    x.keyCode=p.key or -1
    if p.copies then x.keyCopies=p.copies end
    x.visual=p.visual
    if p.visual then p.visual:setInventoryItem(x) end
    x.savedRGBA=nil
    x.savedRed,x.savedGreen,x.savedBlue=p.red,p.green,p.blue
    if x.setColorRed then
        x:setColorRed(p.red or 1) x:setColorGreen(p.green or 1) x:setColorBlue(p.blue or 1)
    end
    x:setColor(p.col or Color.new(1,1,1,1))
    x:setCustomColor(p.col~=nil)
    if p.col and p.visual then p.visual:setTint(ImmutableColor.new(p.col.r,p.col.g,p.col.b)) end
    x:setWorker(p.worker)
    x:setWetCooldown(p.wet or -1)
    x:setStashMap(p.stash)
    x:setInfected(p.infected==true)
    x:setAttachedSlot(p.slot or -1)
    x:setAttachedSlotType(p.slotType)
    x:setAttachedToModel(p.attachment)
    if p.media and x.setRecordedMediaIndex then x:setRecordedMediaIndex(p.media)
    else x.clipIndex,x.recording,x.clipType=p.media or -1,nil,-1 end
    x:setWorldScale(p.scale or 1)
    x:setInitialised(p.initialised==true)
    x:setWorldXRotation(p.x or 0) x:setWorldYRotation(p.y or 0) x:setWorldZRotation(p.z or -1)
    x.modelIndex=p.model
    if p.texture then x:setTexture(api.scriptTexture(p.texture)) end
    if p.hour then
        x.alarmHour,x.alarmMinute,x.enabled=p.hour,p.minute,p.enabled
        x.ringSince,x.ringing,x.forceDontRing=p.since,p.since>=0,p.suppress
    end
    if p.tail then p.tail(x) end
    x:synchWithVisual()
    setStoredID(x,p.id)
end
function item:load(input,version)
    local b=api.bufferCursor(input)
    local p=staged(self,b,version,rootContext())
    apply(self,p)
    input:position(b:position())
end
-- PlayerItem and AddItemInInventory omit the outer byte count.
-- Share the expansion budget across all members of one packet.
function api.readInventoryMembers(input,count)
    local b,context,result=api.bufferCursor(input),rootContext(),ArrayList.new()
    assert(count>=0 and count%1==0 and 3*count<=b:remaining(),'invalid item count')
    charge(context,count)
    for i=1,count do
        local id,tag=b:getShort()%65536,b:getByte()
        assert(tag==-1,'unknown inventory member format')
        local v=assert(create(id),'missing item registry entry')
        local record=staged(v,b,251,context)
        apply(v,record)
        result:add(v)
    end
    input:position(b:position())
    return result
end
local function loadItem(input,version,checkType,target,context)
    local b=api.bufferCursor(input)
    local len=b:getInt()
    assert(len>=3 and len<=b:remaining(),'invalid item frame size')
    local finish=b:position()+len
    b:limit(finish)
    local id,tag=b:getShort()%65536,b:get()
    if checkType~=false then assert(tag==-1,'unknown item format') end
    if target then
        assert(api.editablePreview(target) and target:getRegistry_id()==id,'item registry mismatch')
    else target=create(id) end
    if not target or not family(target) then
        input:position(finish)
        return nil
    end
    local p=staged(target,b,version,context)
    assert(b:position()==finish,'item frame length mismatch')
    apply(target,p)
    target.loadByteCount=len
    input:position(finish)
    return target
end
function InventoryItem.loadItem(input,version,checkType,target)
    return loadItem(input,version,checkType,target,rootContext())
end
function item:createCloneItem()
    if not Core or not Core.debug then return nil end
    local b=api.itemBuffer()
    self:saveWithSize(b,false)
    b:flip()
    local copy=InventoryItem.loadItem(b,251)
    if copy then setStoredID(copy,nil) end
    return copy
end
local groups={}
CompressIdenticalItems=groups
-- Compression state belongs to this VM. Nested containers need
-- independent ordered buckets until the outer writer finishes. Returned
-- lists and buffers delivered to the caller never enter the free list.
local groupPool={count=0}
local function useFrame(run,...)
    local frame=groupPool.head
    if frame then
        groupPool.head,frame.next=frame.next,nil
        groupPool.count=groupPool.count-1
    else
        frame={types={},ordered={},free={},known={}}
    end
    local ok,result=api.protectedCall(run,frame,...)
    for name,row in pairs(frame.types) do
        frame.types[name]=nil
        if #frame.free<128 and #row<=128 then
            for j=#row,1,-1 do row[j]=nil end
            frame.free[#frame.free+1]=row
        end
    end
    for i=#frame.ordered,1,-1 do frame.ordered[i]=nil end
    for i=#frame.known,1,-1 do frame.known[i]=nil end
    if frame.compare and #frame.compare:array()>16384 then frame.compare=nil end
    if groupPool.count<16 then
        frame.next,groupPool.head=groupPool.head,frame
        groupPool.count=groupPool.count+1
    end
    if not ok then error(result,0) end
    return result
end
local function image(x,context,scratch)
    local b=scratch and scratch:clear() or api.itemBuffer()
    saveSized(x,b,false,context)
    return b:flip()
end
local function identical(a,b)
    if a:limit()~=b:limit() then return false end
    -- Length, registry and tag precede the four ID bytes.
    local left,right=a:array(),b:array()
    for i=1,a:limit() do
        if (i<=7 or i>11) and left[i]~=right[i] then return false end
    end
    return true
end
local function writeGroups(frame,output,items,owner,context)
    if not items then output:putShort(0) return end
    if items.getRegistry_id then
        charge(context,1)
        output:putShort(1) output:putInt(1) saveSized(items,output,false,context)
        return
    end
    charge(context,items:size())
    local result=ArrayList.new()
    local ordered,types=frame.ordered,frame.types
    for i=0,items:size()-1 do
        local x=items:get(i)
        local name=x:getFullType()
        if not types[name] then
            types[name]=table.remove(frame.free) or {}
            ordered[#ordered+1]=types[name]
        end
        local row=types[name]
        row[#row+1]=x
    end
    local start,count=output:position(),0
    output:putShort(0)
    for _,row in ipairs(ordered) do
        local i,previous=1,nil
        while i<=#row do
            local head=previous or image(row[i],context)
            local last=i
            previous=nil
            if not (owner and owner:isEquipped(row[i]))
                and not (row[i]:IsInventoryContainer() and not row[i]:isEmpty()) then
                while last<#row do
                    local nextImage=image(row[last+1],context,frame.compare)
                    if not identical(head,nextImage) then
                        previous,frame.compare=nextImage,nil
                        break
                    end
                    frame.compare=nextImage
                    last=last+1
                end
            end
            count=count+1
            assert(count<=32767,'too many inventory groups')
            output:putInt(last-i+1)
            output:put(head)
            result:add(row[i])
            for j=i+1,last do
                output:putInt(frames[row[j]] or row[j]:getID())
                result:add(row[j])
            end
            i=last+1
        end
    end
    local finish=output:position()
    output:position(start)
    output:putShort(count)
    output:position(finish)
    return result
end
local function saveGroups(output,items,owner,context)
    return useFrame(writeGroups,output,items,owner,context)
end
function groups.save(output,items,owner)
    return saveGroups(output,items,owner,rootContext())
end
local function readGroups(frame,input,version,items,includingObsolete,context)
    local b=api.bufferCursor(input)
    local count=b:getShort()
    assert(count>=0 and count*11<=b:remaining(),'invalid inventory group count')
    local expanded,known,all=0,frame.known,ArrayList.new()
    for i=1,count do
        local n=b:getInt()
        local start=b:position()
        assert(n>=1 and (n-1)*4<=b:remaining(),'invalid item run')
        charge(context,n)
        local first=loadItem(b,version,nil,nil,context)
        if first then
            assert(n==1 or not first:IsInventoryContainer() or first:isEmpty(),'invalid grouped bag')
            expanded=expanded+first.loadByteCount*n
            assert(expanded<=67108864,'expanded item run exceeds save limit')
            known[#known+1]=first
            all:add(first)
            local at=all:size()
            for j=2,n do
                b:position(start)
                local nextItem=assert(loadItem(b,version,nil,nil,context),'unavailable item in run')
                known[#known+1]=nextItem
                all:add(nextItem)
            end
            for j=2,n do setStoredID(all:get(at+j-2),b:getInt()) end
        else
            b:position(b:position()+(n-1)*4)
            for j=1,n do all:add(nil) end
        end
    end
    if items then
        items:clear()
        for i=1,#known do items:add(known[i]) end
    end
    if includingObsolete then includingObsolete:clear() includingObsolete:addAll(all) end
    input:position(b:position())
    return all
end
local function loadGroups(input,version,items,includingObsolete,context)
    return useFrame(readGroups,input,version,items,includingObsolete,context)
end
function groups.load(input,version,items,includingObsolete)
    return loadGroups(input,version,items,includingObsolete,rootContext())
end
local function loadFlag(input)
    local flag=input:get()
    assert(flag==0 or flag==1,'invalid container flag')
    return flag==1
end
writeContainer=function(inv,out,context)
    local members=api.containerMembers(inv)
    text(out,inv:getType())
    out:put(inv:isExplored() and 1 or 0)
    local saved=saveGroups(out,members,nil,context)
    out:put(inv:isHasBeenLooted() and 1 or 0)
    out:putInt(inv.capacity)
    return saved
end
readContainer=function(inv,b,version,context,info)
    assert(api.isScratchContainer(inv),'detached container required')
    info=info or {}
    info.kind=readText(b)
    info.explored=loadFlag(b)
    local known=ArrayList.new()
    local all=loadGroups(b,version,known,nil,context)
    info.looted=loadFlag(b)
    info.capacity=b:getInt()
    return api.stageContainer(inv,known,all,info),all
end
local containers=api.containerMethods
function api.stageActorContainer(inv,b,version)
    return readContainer(inv,b,version,rootContext())
end
function containers:save(output,noCompress)
    local staged=api.itemBuffer()
    local saved=writeContainer(self,staged,rootContext())
    output:put(staged:flip())
    return saved
end
function containers:load(input,version)
    local b=api.bufferCursor(input)
    local commit,all=readContainer(self,b,version,rootContext())
    commit()
    input:position(b:position())
    return all
end
function api.saveModFields(out,t)
    assert(not out:isReadOnly(),'read-only table buffer')
    local size=encode(t,api.bufferRegion(out))
    out:position(out:position()+size)
end
function api.loadModFields(b)
    local data,size=decode(api.bufferRegion(b))
    b:position(b:position()+size)
    return data
end
"#;
