//! Manual selections and output previews for script callers. They never
//! authorize a transaction. Only handcraft_request reserves physical IDs.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, x: f64| Ok(x as f32))?;
    for code in [ITEMS, DATA, FLOWS, PREVIEW] {
        lua.load(code).set_mode(ChunkMode::Text).call::<()>((single.clone(), api))?;
    }
    Ok(())
}

const ITEMS: &str = r#"
local rows={}
local mt={__index=rows,__metatable=false}
ItemDataList={}
local data=setmetatable({},{__mode='k'})
local function reserve(state,capacity)
    for i=#state.pool+1,capacity do
        state.pool[i]={done=false,existing=false}
    end
end
function ItemDataList.new(capacity)
    if capacity==nil then capacity=0 end
    assert(type(capacity)=='number' and capacity>=0 and capacity<=2147483647 and capacity%1==0,
        'invalid item capacity')
    local state={pool={},n=0,left=0,peak=0}
    reserve(state,capacity)
    local view=setmetatable({},mt)
    data[view]=state
    return view
end
local function at(self,i)
    local state=data[self]
    assert(i>=0 and i<state.n and i%1==0,'invalid item index')
    return state.pool[i+1]
end
function rows:clear()
    local state=data[self]
    state.n,state.left=0,0
end
function rows:reset()
    local state=data[self]
    for i=1,state.peak do
        local row=state.pool[i]
        row.script,row.item,row.done=nil,nil,false
    end
    state.n,state.left,state.peak=0,0,0
end
function rows:size() return data[self].n end
function rows:getItem(i) return at(self,i).script end
function rows:getInventoryItem(i) return at(self,i).item end
function rows:isProcessed(i) return at(self,i).done end
function rows:setProcessed(i)
    local row=at(self,i)
    if not row.done then
        local state=data[self]
        state.left=state.left-1
        row.done=true
    end
end
function rows:hasUnprocessed() return data[self].left>0 end
function rows:getUnprocessed(items,includeExisting)
    local state=data[self]
    for i=1,state.n do
        local row=state.pool[i]
        if not row.done and (includeExisting or not row.existing) and row.item then items:add(row.item) end
    end
end
function rows:addItem(value,existing)
    local script,item=value,nil
    if value.getScriptItem then script,item=value:getScriptItem(),value end
    local state=data[self]
    local i,capacity=state.n+1,#state.pool
    if i>=capacity then reserve(state,math.max(math.floor(capacity*1.75),i+32)) end
    local row=state.pool[i]
    row.script,row.item,row.done,row.existing=script,item,false,existing==true
    state.n,state.left,state.peak=i,state.left+1,math.max(i,state.peak)
end
"#;

const DATA: &str = r#"
local float,api=...
local max=float(3.4028234663852886e38)
local list=ArrayList.new
local data,cache,input,output={},{},{},{}
local imt,omt={__index=input,__metatable=false},{__index=output,__metatable=false}
setmetatable(input,{__index=cache})
setmetatable(output,{__index=cache})
-- Recycle backing records, never the Lua handles kept by script callbacks.
-- A released record must not give its original handle a new owner's rows.
local live=setmetatable({},{__mode='k'})
local free={}
local mt={__metatable=false}
function mt.__index(d,key)
    local record=live[d]
    if record and record[key]~=nil then return record[key] end
    return data[key]
end
function mt.__newindex(d,key,v)
    local record=assert(live[d],'released craft data')
    record[key]=v
end
local function nextField(d,key)
    local record=live[d]
    if record then return next(record,key) end
end
function mt.__pairs(d) return nextField,d,nil end
local function retire(d)
    local record=live[d]
    live[d]=nil
    if #free>=32 then return end
    local n=0
    for k in pairs(record) do
        n=n+1
        if n>64 then return end
        record[k]=nil
    end
    free[#free+1]=record
end
local function construct(record,mode,inResources,inItems,outResources,outItems)
    local d=setmetatable({},mt)
    live[d]=record
    record.inputs,record.outputs=list(),list()
    record.toOutput=ItemDataList.new(32)
    record.used,record.viableItems,record.viableResources=list(),list(),list()
    record.elapsed,record.mode=0,mode
    record.inResources,record.inItems=inResources,inItems
    record.outResources,record.outItems=outResources,outItems
    d:clearRecipe()
    return d
end
CraftRecipeData={}
function CraftRecipeData.Alloc(...)
    local n=#free
    local record=free[n]
    if record then free[n]=nil end
    return construct(record or {},...)
end
function CraftRecipeData.new(...)
    if select('#',...)==0 then return construct({},CraftMode.Automation,true,false,true,false) end
    return construct({},...)
end
function CraftRecipeData.Release(d)
    if not live[d] or api.callingRecipe(d) or data.reset(d)==false then return false end
    retire(d)
end
function data:getCharacter() return self.character end
function data:setCharacter(character) self.character=character end
function data:setMonitor(monitor) self.monitor=monitor end
function data:getRecipe() return self.recipe end
function data:isAllowInputResources() return self.inResources end
function data:isAllowInputItems() return self.inItems end
function data:isAllowOutputResources() return self.outResources end
function data:isAllowOutputItems() return self.outItems end
function data:getToOutputItems() return self.toOutput end
function data:getModData()
    if not self.mod then self.mod={} end
    return self.mod
end
function data:getElapsedTime() return self.elapsed end
function data:setElapsedTime(v) self.elapsed=v end
function data:isFinished() return self.elapsed>=self.recipe:getTime() end
function data:getCalculatedVariableInputRatio() return self.ratio end
function data:setCalculatedVariableInputRatio(v) self.ratio=float(v) end
function data:getVariableInputRatio() return self.ratio==max and 1 or self.ratio end
function data:setTargetVariableInputRatio(v) self.target=float(v) end
function data:clearTargetVariableInputRatio() self.target=max end
function data:isVariableAmount()
    for i=0,self.inputs:size()-1 do
        if self.inputs:get(i).line:isVariableAmount() then return true end
    end
    return false
end
function cache:getRecipeData() return self.owner end
function cache:getMostRecentItem() return self.last end
function cache:setMostRecentItemNull() self.last=nil end
function cache:getAppliedItemsCount() return self.applied:size() end
function cache:getAppliedItem(i) return self.applied:get(i) end
function cache:getFirstAppliedItem() if not self.applied:isEmpty() then return self.applied:get(0) end end
function cache:hasAppliedItem(item) return self.applied:contains(item) end
function cache:hasAppliedItemType(script)
    for i=0,self.applied:size()-1 do
        if self.applied:get(i):getScriptItem()==script then return true end
    end
    return false
end
function cache:addAppliedItem(item)
    assert(not self:hasAppliedItem(item),'item already allocated')
    self.applied:add(item)
    self.last=item
end
function cache:addAppliedItemsToList(items) items:addAll(self.applied) end
function cache:isMoveToOutputs() return self.move end
function cache:setMoveToOutputs(move) self.move=move end
function cache:softResetInput()
    self.last=nil
    self.applied:clear()
    self.fluidSample:clear()
    self.fluidConsume:clear()
    self.usesConsumed,self.fluidConsumed,self.energyConsumed=0,0,0
end
function cache:softResetOutput()
    self.applied:clear()
    self.usesCreated,self.fluidCreated,self.energyCreated=0,0,0
end
function cache:softReset() self:softResetInput() self:softResetOutput() end
function cache:clearCache()
    self.move,self.cached=false,false
    self:softReset()
end
local function newCache(meta)
    local row=setmetatable({applied=list(),fluidSample=FluidSample.Alloc(),
        fluidConsume=FluidConsume.Alloc()},meta)
    return row
end
local function resetInput(row)
    row:clearCache()
    row.line,row.owner,row.cached=nil,nil,false
    row.items:clear()
end
local function entry(owner,line,meta)
    local value=newCache(meta)
    if meta==imt then
        value.items=list()
        resetInput(value)
    else value:clearCache() end
    value.owner,value.line=owner,line
    return value
end
function data:clearCaches()
    if api.pendingCraft and api.pendingCraft(self) then return false end
    self.consumed,self.matched=false,false
    self.overfilled=nil
    for i=0,self.inputs:size()-1 do self.inputs:get(i):clearCache() end
    for i=0,self.outputs:size()-1 do self.outputs:get(i):clearCache() end
    self.toOutput:clear()
    self.used:clear()
    if self.mod then for k in pairs(self.mod) do self.mod[k]=nil end end
    self.ratio=1
end
function data:clearRecipe()
    if api.pendingCraft and api.pendingCraft(self) then return false end
    self.recipe=nil
    self.inputs:clear()
    self.outputs:clear()
    self:clearCaches()
    self.viableItems:clear()
    self.viableResources:clear()
    self:clearTargetVariableInputRatio()
end
function data:reset()
    if not live[self] or api.pendingCraft and api.pendingCraft(self) then return false end
    self.inResources,self.inItems,self.outResources,self.outItems=true,false,true,false
    self.mode,self.elapsed,self.monitor=CraftMode.Automation,0,nil
    self.toOutput:reset()
    self:clearRecipe()
end
function data:setRecipe(recipe)
    if api.pendingCraft and api.pendingCraft(self) then return false end
    if not recipe then self:clearRecipe() return end
    if recipe==self.recipe then self:clearCaches() return end
    self:clearRecipe()
    self.recipe=recipe
    local ins,outs=recipe:getInputs(),recipe:getOutputs()
    for i=0,ins:size()-1 do self.inputs:add(entry(self,ins:get(i),imt)) end
    for i=0,outs:size()-1 do self.outputs:add(entry(self,outs:get(i),omt)) end
end
function data:getDataForInputScript(script)
    if not script then return nil end
    for i=0,self.inputs:size()-1 do
        local v=self.inputs:get(i)
        if v.line==script or v.line.consumeFromItem==script then return v end
    end
end
function data:getDataForOutputScript(script)
    for i=0,self.outputs:size()-1 do
        local v=self.outputs:get(i)
        if v.line==script then return v end
    end
end
function input:getInputScript() return self.line end
function output:getOutputScript() return self.line end
function input:isDestroy() return self.line:isDestroy() end
function input:isCachedCanConsume() return self.cached end
function input:getManualInputItems(dest) dest:addAll(self.items) end
function input:getInputItemCount() return self.items:size() end
function input:getInputItemUses()
    if self.line:isItemCount() then return self:getInputItemCount() end
    local uses=0
    for i=0,self.items:size()-1 do uses=uses+self.items:get(i):getCurrentUses() end
    return uses
end
function input:getInputItemFluidUses()
    local amount=0
    for i=0,self.items:size()-1 do
        local fluid=self.items:get(i):getFluidContainer()
        if fluid then amount=float(amount+fluid:getAmount()) end
    end
    return amount
end
function input:getFirstInputItem() if not self.items:isEmpty() then return self.items:get(0) end end
function input:getLastInputItem()
    if not self.items:isEmpty() then return self.items:get(self.items:size()-1) end
end
function input:isInputItemsSatisfied()
    if self.items:isEmpty() then return false end
    local count=self.line:getIntAmount()
    for i=0,self.items:size()-1 do
        if not self.line:canUseItem(self.items:get(i),self.owner.character) then return false end
    end
    return self.items:size()>=count
end
function input:isInputItemsSatisifiedToMaximum()
    local needed=math.min(self.line:getAmount()*self.owner.target,self.line:getIntMaxAmount())
    return self:isInputItemsSatisfied() and self.items:size()>=math.floor(needed)
end
function input:acceptsInputItem(item)
    return item~=nil and self.line:getResourceType()==ResourceType.Item and not self.items:contains(item)
        and self.line:canUseItem(item,self.owner.character)
end
function input:addInputItem(item)
    if not self:acceptsInputItem(item) or self:isInputItemsSatisifiedToMaximum() then return false end
    self.items:add(item)
    return true
end
function input:removeInputItem(item) return self.items:remove(item) end
function input:verifyInputItems(playerItems)
    for i=self.items:size()-1,0,-1 do
        local item=self.items:get(i)
        if not self.line:isKeep() or not playerItems:contains(item)
            or not self.line:canUseItem(item,self.owner.character) then self.items:remove(i) end
    end
end
function data:getInputItems(i) return self.inputs:get(i).items end
function data:getFirstManualInputFor(script)
    local row=self:getDataForInputScript(script)
    if row then return row:getFirstInputItem() end
end
function data:getManualInputsFor(script,dest)
    local row=self:getDataForInputScript(script)
    if row then row:getManualInputItems(dest) end
    return dest
end
function data:clearManualInputs(which)
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        if not which or row==which then row.items:clear() end
    end
end
function data:setManualInputsFor(script,items)
    local row=self:getDataForInputScript(script)
    if not row then return false end
    row.items:clear()
    for i=0,items:size()-1 do
        local item=items:get(i)
        local world=item.getWorldItem and item:getWorldItem()
        if (item:getContainer() or world and world:getWorldObjectIndex()~=-1) and not self:containsInputItem(item) then
            row:addInputItem(item)
        end
    end
    return row:isInputItemsSatisfied()
end
function data:containsInputItem(a,b)
    if b then return a.items:contains(b) end
    for i=0,self.inputs:size()-1 do if self.inputs:get(i).items:contains(a) then return true end end
    return false
end
function data:removeInputItem(item)
    for i=0,self.inputs:size()-1 do if self.inputs:get(i):removeInputItem(item) then return true end end
    return false
end
function data:areAllInputItemsSatisfied()
    for i=0,self.inputs:size()-1 do if not self.inputs:get(i):isInputItemsSatisfied() then return false end end
    return true
end
function data:canOfferInputItem(a,b)
    if type(b)=='table' then
        local row=self:getDataForInputScript(a)
        return row~=nil and row:acceptsInputItem(b)
    end
    for i=0,self.inputs:size()-1 do if self.inputs:get(i):acceptsInputItem(a) then return true end end
    return false
end
local function offer(d,row,item,replace)
    if not row or row.owner~=d or not row:acceptsInputItem(item) or d:containsInputItem(item) then return false end
    local first=row:getFirstInputItem()
    if first and row.line:isExclusive() and first:getFullType()~=item:getFullType() then
        if not replace then return false end
        row.items:clear()
    end
    if replace and row:isInputItemsSatisifiedToMaximum() then row:removeInputItem(row:getLastInputItem()) end
    return row:addInputItem(item)
end
function data:offerInputItem(script,item)
    return offer(self,self:getDataForInputScript(script),item,false)
end
function data:offerAndReplaceInputItem(a,b)
    if b then return offer(self,a,b,true) end
    for i=0,self.inputs:size()-1 do if offer(self,self.inputs:get(i),a,true) then return true end end
    return false
end
local function readFlag(b)
    local n=b:get()
    assert(n==0 or n==1,'invalid crafting flag')
    return n==1
end
local function scalar(n)
    assert(math.abs(n)<=3.4028234663852886e38,'invalid crafting value')
    return n
end
function cache:saveInputs(out)
    out:put(self.move and 1 or 0)
    out:putFloat(scalar(self.usesConsumed))
    out:putFloat(scalar(self.fluidConsumed))
    out:putFloat(scalar(self.energyConsumed))
    FluidSample.Save(self.fluidSample,out)
    FluidConsume.Save(self.fluidConsume,out)
    CompressIdenticalItems.save(out,self.applied,nil)
    CompressIdenticalItems.save(out,self.last)
    out:put(self.cached and 1 or 0)
end
function cache:loadInputs(input,version)
    local b=api.bufferCursor(input)
    local move,uses=readFlag(b),scalar(b:getFloat())
    local liquid,energy=scalar(b:getFloat()),scalar(b:getFloat())
    local sample=FluidSample.Load(b,version)
    local consume=FluidConsume.Load(b,version)
    local applied,latest=list(),list()
    local all=CompressIdenticalItems.load(b,version,applied)
    assert(all:size()==applied:size(),'unavailable recipe component')
    all=CompressIdenticalItems.load(b,version,latest)
    assert(all:size()==latest:size() and all:size()<=1,'invalid recent item')
    local cached=readFlag(b)
    local last=not latest:isEmpty() and latest:get(0) or nil
    if last then
        local match
        for i=0,applied:size()-1 do
            local obj=applied:get(i)
            if api.savedPreviewId(obj)==api.savedPreviewId(last) then
                assert(not match and obj:getRegistry_id()==last:getRegistry_id()
                    and obj:getFullType()==last:getFullType(),'ambiguous recipe component')
                match=obj
            end
        end
        last=assert(match,'missing recent recipe component')
    end
    self.move,self.cached,self.usesConsumed=move,cached,uses
    self.fluidConsumed,self.energyConsumed=liquid,energy
    self.fluidSample:release()
    self.fluidConsume:release()
    self.fluidSample,self.fluidConsume=sample,consume
    self.applied,self.last=applied,last
    input:position(b:position())
end
function data:save(out)
    local recipe=self.recipe
    if recipe then assert(recipe.getScriptVersion and recipe:getScriptVersion(),'recipe version unavailable') end
    local block=ByteBlock.Start(out,ByteBlock.Mode.Save)
    out:put(recipe and 1 or 0)
    if recipe then
        GameWindow.WriteString(out,recipe:getScriptObjectFullType())
        out:putLong(recipe:getScriptVersion())
    end
    out:putDouble(self.elapsed)
    out:putInt(self.inputs:size())
    for i=0,self.inputs:size()-1 do self.inputs:get(i):saveInputs(out) end
    if self.mod and next(self.mod) then
        out:put(1) api.saveModFields(out,self.mod)
    else out:put(0) end
    out:put(self.consumed and 1 or 0)
    out:putFloat(scalar(self.target))
    ByteBlock.End(out,block)
end
function data:load(input,version,recipe,invalidated)
    if api.pendingCraft(self) then return false end
    local staged
    local b=api.bufferCursor(input)
    local block=ByteBlock.Start(b,ByteBlock.Mode.Load)
    local finish=b:position()+block:length()
    b:limit(finish)
    local function cancel()
        ByteBlock.SkipAndEnd(b,block)
        if staged then retire(staged) end
        self:clearRecipe()
        self.elapsed=0
        input:position(finish)
        return false
    end
    if invalidated then return cancel() end
    if version<238 or readFlag(b) then
        local name,hash=b:getUTF(),b:getLong()
        recipe=getScriptManager():getCraftRecipe(name)
        if not recipe or not recipe.getScriptVersion or tostring(hash)~=tostring(recipe:getScriptVersion()) then return cancel() end
    end
    local elapsed=version>=238 and b:getDouble() or 0
    assert(elapsed>=0 and elapsed<math.huge,'invalid elapsed time')
    local n=b:getInt()
    staged=CraftRecipeData.Alloc(self.mode,self.inResources,self.inItems,self.outResources,self.outItems)
    staged:setRecipe(recipe)
    if staged.inputs:size()~=n then return cancel() end
    for i=0,n-1 do staged.inputs:get(i):loadInputs(b,version) end
    if readFlag(b) then staged.mod=api.loadModFields(b) end
    staged.consumed=readFlag(b)
    if version>=235 then staged.target=scalar(b:getFloat()) staged.ratio=staged.target end
    if not block:verify(b) then return cancel() end
    ByteBlock.End(b,block)
    if api.pendingCraft(self) then retire(staged); return false end
    self:clearRecipe()
    self.inputs,self.outputs=staged.inputs,staged.outputs
    for _,rows in ipairs({self.inputs,self.outputs}) do
        for i=0,rows:size()-1 do rows:get(i).owner=self end
    end
    self.recipe,self.elapsed,self.mod=recipe,elapsed,staged.mod
    self.consumed,self.target,self.ratio=staged.consumed,staged.target,staged.ratio
    -- Ownership moved above. Resetting staged here would clear live inputs.
    retire(staged)
    input:position(finish)
    return true
end
CraftRecipeData.methods=data
"#;

const FLOWS: &str = r#"
local float,api=...
local data=CraftRecipeData.methods
local function enabled(row,mode,tick)
    local line=row.line
    return line:isApplyOnTick()==tick and (not line:isHandcraftOnly() or mode==CraftMode.Handcraft)
        and (not line:isAutomationOnly() or mode==CraftMode.Automation)
end
local function validate(line,slot)
    local kind=line:getResourceType()
    return (kind==ResourceType.Fluid or kind==ResourceType.Energy) and kind==slot:getType()
        and not line:isVariableAmount() and line:getAmount()>0
end
local function draw(row,slot,left)
    local line=row.line
    if not validate(line,slot) or slot:isEmpty() then return end
    local vessel=slot:getFluidContainer()
    local capacity=vessel and slot:getFluidCapacity() or slot:getEnergyCapacity()
    local amount=left[slot] or (vessel and slot:getFluidAmount() or slot:getEnergyAmount())
    if line:hasFlag(InputFlag.IsFull) and amount<capacity then return end
    local required=line:getAmount()
    if vessel then
        if not line:isFluidMatch(vessel) then return end
        if amount<required and line:isItemCount() then return end
        required=math.min(required,amount)
        if required<0.00001 then return end
    elseif amount<required or not line:isEnergyMatch(slot:getEnergy()) then return end
    if not line:isKeep() then left[slot]=float(amount-required) end
    return {row=row,slot=slot,amount=required,vessel=vessel,keep=line:isKeep()}
end
local function fill(row,slots,used)
    local line=row.line
    local kind=line:getResourceType()
    local typeValue=kind==ResourceType.Fluid and line:getFluid() or line:getEnergy()
    if not typeValue then return end
    local slot=CraftUtil.findResourceOrEmpty(ResourceIO.Output,slots,typeValue,line:getAmount(),nil,used)
    if not slot or not validate(line,slot) or slot:isFull() then return end
    local vessel=slot:getFluidContainer()
    local stored=vessel and slot:getFluidAmount() or slot:getEnergyAmount()
    local limit=vessel and slot:getFluidCapacity() or slot:getEnergyCapacity()
    local empty=stored>0 and line:hasFlag(OutputFlag.ForceEmpty)
    if empty then stored=0 end
    if stored>0 and line:hasFlag(OutputFlag.IsEmpty) then return end
    if vessel then
        if not vessel:canAddFluid(typeValue) then return end
    elseif slot:getEnergy()~=typeValue then return end
    local room=float(limit-stored)
    local amount=line:hasFlag(OutputFlag.AlwaysFill) and room or math.min(line:getAmount(),room)
    if amount<=0 or amount<line:getAmount() and line:hasFlag(OutputFlag.RespectCapacity) then return end
    used:add(slot)
    return {row=row,slot=slot,amount=amount,vessel=vessel,empty=empty,value=typeValue,chance=line:getChance()}
end
local function consume(step)
    local v,n,row=step.vessel,step.amount,step.row
    if v then
        local sample=v:createFluidSample(n)
        row.fluidSample:combineWith(sample)
        sample:release()
        if not step.keep then
            local taken=v:removeFluid(n,true)
            row.fluidConsume:combineWith(taken)
            taken:release()
            step.slot:setDirty()
        end
        row.fluidConsumed=float(row.fluidConsumed+n)
    else
        if not step.keep then step.slot:setEnergyAmount(step.slot:getEnergyAmount()-n) end
        row.energyConsumed=float(row.energyConsumed+n)
    end
end
local function create(step)
    if step.chance<1 and ZombRandFloat(0,1)>step.chance then return end
    if step.vessel then
        if step.empty then step.vessel:Empty() end
        step.vessel:addFluid(step.value,step.amount)
        step.slot:setDirty()
        step.row.fluidCreated=float(step.row.fluidCreated+step.amount)
    else
        local old=step.empty and 0 or step.slot:getEnergyAmount()
        step.slot:setEnergyAmount(old+step.amount)
        step.row.energyCreated=float(step.row.energyCreated+step.amount)
    end
end
local function flow(d,slots,output,tick,commit)
    if not d.recipe then return false end
    local lines=output and d.outputs or d.inputs
    local host,plan,seen=nil,{},{}
    local candidates,used,left=ArrayList.new(),HashSet.new(),{}
    for i=0,(slots and slots:size() or 0)-1 do
        local v=slots:get(i)
        if v and v:getType()~=ResourceType.Item then
            local owner=api.flowOwner(d,v,output)
            if owner then
                if seen[v] or host and host~=owner then return false end
                host,seen[v]=owner,true
                candidates:add(v)
            end
        end
    end
    for i=0,lines:size()-1 do
        local row=lines:get(i)
        if enabled(row,d.mode,tick) and row.line:getResourceType()~=ResourceType.Item then
            if output and not d.outResources or not output and not d.inResources then return false end
            local step
            if output then step=fill(row,candidates,used)
            else
                for j=0,candidates:size()-1 do
                    step=draw(row,candidates:get(j),left)
                    if step then break end
                end
            end
            if not step then return false end
            plan[#plan+1]=step
        end
    end
    for _,step in ipairs(plan) do
        if api.flowOwner(d,step.slot,output)~=host then return false end
    end
    for _,step in ipairs(plan) do
        if commit then
            if output then create(step) else consume(step) end
        end
        if not output then
            step.row.cached=true
            if not d.viableResources:contains(step.slot) then d.viableResources:add(step.slot) end
        end
    end
    return true
end
function data:consumeOnTickInputs(resources)
    return flow(self,resources,false,true,true)
end
function data:createOnTickOutputs(resources)
    return flow(self,resources,true,true,true)
end
-- Whole items use the inventory reservation planner. A station cannot
-- spend a partial mixed plan when an item slot is still unresolved.
function api.stationFlow(d,slots,output,commit)
    if not slots or slots:isEmpty() then return end
    local lines=output and d.outputs or d.inputs
    local matches=false
    for i=0,lines:size()-1 do
        local row=lines:get(i)
        if enabled(row,d.mode,false) then
            if row.line:getResourceType()==ResourceType.Item then return end
            matches=true
        end
    end
    if matches then return flow(d,slots,output,false,commit) end
end
"#;

const PREVIEW: &str = r#"
local float,api=...
local data=CraftRecipeData.methods
CraftRecipeData.methods=nil
local list=ArrayList.new
CraftRecipeManager=CraftRecipeManager or {}
local manager=CraftRecipeManager
function manager.isItemValidForInputScript(input,item,chr)
    return input:getResourceType()==ResourceType.Item and not api.previewSpent(item)
        and input:canUseItem(item,chr)
end
function manager.validateHasRequiredSkill(recipe,chr,containers)
    return recipe:characterHasRequiredSkills(chr)
        or containers~=nil and recipe:validateBenefitFromRecipeAtHand(chr,containers)
end
function manager.isValidRecipeForCharacter(recipe,chr,monitor,containers)
    if not recipe then return false end
    if not chr then return true end
    return manager.validateHasRequiredSkill(recipe,chr,containers)
        and (not recipe:needToBeLearn() or chr:isRecipeKnown(recipe,true))
end
local function active(line,mode)
    return (not line:isHandcraftOnly() or mode==CraftMode.Handcraft)
        and (not line:isAutomationOnly() or mode==CraftMode.Automation) and not line:isApplyOnTick()
end
function data:setEatPercentage(value) self.eat=math.max(0,math.min(100,value)) end
function data:getEatPercentage() return self.eat or 0 end
function data:populateInputs(player,items,resources,clear)
    if not self.recipe then return end
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        if clear then row.items:clear() end
        for j=0,items:size()-1 do
            if row:isInputItemsSatisfied() then break end
            self:offerInputItem(row.line,items:get(j))
        end
    end
end
function data:getAllViableItemsCount() return self.viableItems:size() end
function data:getAllViableResourcesCount() return self.viableResources:size() end
function data:getViableItem(index) return self.viableItems:get(index) end
function data:getViableResource(index) return self.viableResources:get(index) end
local function count(row,items,consumed,limit)
    local line,quantity=row.line,0
    if items then
        for i=0,items:size()-1 do
            local item=items:get(i)
            if line:canUseItem(item,row.owner.character) and (not limit or row:hasAppliedItemType(item:getScriptItem())) then
                local uses=line:isItemCount() and 1 or item:getCurrentUses()
                quantity=quantity+uses/line:getRelativeScale(item:getFullType())
                consumed:add(item)
            end
        end
    end
    quantity=quantity+0.00001
    if line:isKeep() then return quantity>=line:getIntAmount() and 100 or 0 end
    return math.floor(quantity/line:getAmount())
end
local function resourceCount(row,resources,selected,limit)
    local total=0
    if not resources then return total end
    for i=0,resources:size()-1 do
        local slot=resources:get(i)
        if slot:getType()==ResourceType.Item then
            local used=list()
            total=total+count(row,slot:getStoredItems(),used,limit)
            if not used:isEmpty() then selected:add(slot) end
        end
    end
    return math.min(100,total)
end
function data:getPossibleCraftCount(resources,items,usedResources,consumed,limit)
    usedResources:clear()
    consumed:clear()
    local result=100
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        result=math.min(result,count(row,items,consumed,limit)+resourceCount(row,resources,usedResources,limit))
        if result==0 then break end
    end
    return result
end
-- A server does not subtract client timed-action queue entries. The
-- preview planner asks for each candidate only once in script order.
function manager.getAutoCraftCountItems(recipe,items)
    local worst=0
    local inputs=recipe:getInputs()
    for i=0,inputs:size()-1 do
        local line=inputs:get(i)
        if line:getResourceType()==ResourceType.Item then
            local full,current,n=0,0,line:getIntAmount()
            if n<=0 then return 0 end
            for j=0,items:size()-1 do
                local v=items:get(j)
                if manager.isItemValidForInputScript(line,v,nil) then
                    if not line:isKeep() then full=full+1
                    elseif line:hasConsumeFromItem() then current=current+math.floor(v:getCurrentUses()/n)
                    else current=current+1 end
                end
            end
            -- The stock accumulator starts at zero even for the first input.
            if full>0 then worst=math.min(worst,math.floor(full/n))
            elseif current>0 then worst=math.min(worst,current) end
            if worst==0 then break end
        end
    end
    return math.max(0,worst)
end
local function selectRow(d,row,items,used,chr)
    local line=row.line
    if not active(line,d.mode) then return true end
    if line:getResourceType()~=ResourceType.Item or not items or items:isEmpty() then return false end
    local required=line:getIntAmount()
    if required<=0 then return false end
    local possible=line:getPossibleInputItems()
    local groups,seen={},{}
    for i=0,items:size()-1 do
        local item=items:get(i)
        if item and not used[item] and not seen[item] and not api.inResource(item) and item.getScriptItem then
            seen[item]=true
            local script=item:getScriptItem()
            if script then
                local candidates=groups[script] or {}
                candidates[#candidates+1]=item
                groups[script]=candidates
            end
        end
    end
    local chosen={}
    for i=0,possible:size()-1 do
        local script=possible:get(i)
        local candidates=groups[script]
        if candidates then
            groups[script]=nil
            for _,item in ipairs(candidates) do
                if manager.isItemValidForInputScript(line,item,chr) then
                    if not d.viableItems:contains(item) then d.viableItems:add(item) end
                    if #chosen<required then chosen[#chosen+1]=item end
                end
            end
            if #chosen>=required then break end
            if line:isExclusive() then chosen={} end
        end
    end
    if #chosen~=required then return false end
    for _,item in ipairs(chosen) do
        used[item]=true
        d.used:add(item)
        row:addAppliedItem(item)
    end
    return true
end
local applySelected
-- Stage a script-only preview using one matched physical item per ordinary
-- input slot. Only the native planner may apply those IDs to a player image.
local function selectItems(self,chr,resources,override,forceAll,clearViable,consume)
    if self.consumed then return true end
    if self.recipe and not self.recipe:canBeDoneInDark() and chr and chr.tooDarkToRead and chr:tooDarkToRead() then
        return false
    end
    self:clearCaches()
    if clearViable then self.viableItems:clear() self.viableResources:clear() end
    if not self.recipe then return false end
    if self.inResources and not override then
        local ok=api.stationFlow(self,resources,false,consume)
        if ok~=nil then
            self.matched,self.consumed=ok and not consume,ok and consume
            return ok
        end
    end
    local plain=not resources or resources:isEmpty()
    if api.supportsWholeRecipeInputs and not api.supportsWholeRecipeInputs(self.recipe,
        consume and plain,plain) then return false end
    if resources and not resources:isEmpty() then
        return self.inResources and not override and
            api.selectCraftResources(self,chr,resources,active,manager,forceAll,consume)
    end
    if not self.inItems then return false end
    local used,complete={},true
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        row.cached=selectRow(self,row,override or row.items,used,chr)
        if not row.cached then
            complete=false
            if not forceAll then break end
        end
    end
    if not complete then return false end
    if not applySelected(self,consume,chr) then return false end
    self.matched,self.consumed=not consume,consume
    return true
end
function data:canConsumeInputs(resources,override,forceAll,clearViable)
    return selectItems(self,self.character,resources,override,forceAll,clearViable,false)
end
function data:consumeInputs(resources)
    return selectItems(self,self.character,resources,nil,false,false,true)
end
function data:canPerform(chr,resources,override,forceAll,containers)
    return manager.isValidRecipeForCharacter(self.recipe,chr,self.monitor,containers)
        and selectItems(self,chr,resources,override,forceAll,false,false)
        and self:canCreateOutputs(nil,chr)
end
-- Nested recipe lines act on one item. Plan the capacity change while
-- custody is still intact and share the rules with kept input items.
local function addition(line,v)
    local kind=line:getResourceType()
    local stored,limit,vessel,field
    local requested=line:getAmount()
    if kind==ResourceType.Fluid then
        vessel=v:getFluidContainer()
        if not api.writableFluid(vessel) or vessel.entity~=v or vessel:isFull()
            or not vessel:canAddFluid(line:getFluid()) then return end
        stored,limit,field=vessel:getAmount(),vessel:getCapacity(),'fluidCreated'
    else
        if not v:IsDrainable() then return end
        if kind==ResourceType.Energy then
            if not v:isEnergy() or not line:isEnergyMatch(v) then return end
            field='energyCreated'
        elseif kind==ResourceType.Item then field='usesCreated'
        else return end
        stored,limit=v:getCurrentUses(),v:getMaxUses()
        requested=requested>0 and math.floor(requested) or 1
    end
    local empty=stored>0 and line:hasFlag(OutputFlag.ForceEmpty)
    if empty then stored=0 end
    if stored>0 and line:hasFlag(OutputFlag.IsEmpty) then return end
    local room=float(limit-stored)
    local n=line:hasFlag(OutputFlag.AlwaysFill) and room or math.min(room,requested)
    if n<=0 or n<requested and line:hasFlag(OutputFlag.RespectCapacity) then return end
    return {item=v,line=line,field=field,amount=n,empty=empty,vessel=vessel,limit=limit}
end
local function missed(line)
    return line:getChance()<1 and ZombRandFloat(0,1)>line:getChance()
end
local function fill(step)
    local v,line,fc=step.item,step.line,step.vessel
    if step.empty then
        if fc then fc:Empty() else v:setCurrentUses(0) end
    end
    if missed(line) then return 0 end
    if fc then fc:addFluid(line:getFluid(),step.amount)
    else v:setCurrentUses(math.min(v:getCurrentUses()+step.amount,step.limit)) end
    return step.amount
end
local function removal(line,item)
    local child=line:getConsumeFromItemScript()
    local kind=child:getResourceType()
    local amount=child:getAmount()
    if kind==ResourceType.Fluid then
        local fc=item:getFluidContainer()
        if not api.writableFluid(fc) or fc.entity~=item or not child:isFluidMatch(fc)
            or child:isFull() and not fc:isFull() or line:isItemCount() and fc:getAmount()<amount then return end
        local take=math.min(fc:getAmount(),amount)
        if take<0.00001 then return end
        return {amount=take,keep=child:isKeep(),vessel=fc,field='fluidConsumed'}
    end
    if not item:IsDrainable() or child:isFull() and not item:isFullUses() then return end
    local field
    if kind==ResourceType.Energy then
        if not child:isEnergyMatch(item) then return end
        if amount<=0 then amount=1 end
        field='energyConsumed'
    elseif kind==ResourceType.Item and child:containsItem(item:getScriptItem()) then
        amount=math.max(0,amount)
        field='usesConsumed'
    else return end
    amount=math.floor(amount)
    if item:getCurrentUses()<amount then return end
    return {amount=amount,keep=child:isKeep(),field=field}
end
local function removeContents(row,item,step)
    local fc,n=step.vessel,step.amount
    if fc then
        local sample=fc:createFluidSample(n)
        row.fluidSample:combineWith(sample)
        sample:release()
        if not step.keep then
            local portion=fc:removeFluid(n,true)
            row.fluidConsume:combineWith(portion)
            portion:release()
        end
    elseif not step.keep then item:setCurrentUses(item:getCurrentUses()-n) end
    row[step.field]=n
end
local function retainedWear(input)
    if not input:isKeep() then return end
    if input:hasFlag(InputFlag.MayDegradeHeavy) then return 1 end
    if input:hasFlag(InputFlag.MayDegrade) then return 2 end
    if input:hasFlag(InputFlag.MayDegradeLight) then return 3 end
    if input:hasFlag(InputFlag.MayDegradeVeryLight) then return 6 end
end
applySelected=function(d,commit,actor)
    if commit and not api.consumePreviews(d.inputs,nil,true) then return false end
    local steps={}
    for i=0,d.inputs:size()-1 do
        local row=d.inputs:get(i)
        local line=row.line
        if active(line,d.mode) then
            if row:getAppliedItemsCount()~=line:getIntAmount() then return false end
            local consume,create=line:hasConsumeFromItem(),line:hasCreateToItem()
            if (consume or create) and (line:getIntAmount()~=1 or not line:isKeep() and not line:isDestroy()) then return false end
            row:setMoveToOutputs(line:isKeep())
            for j=0,row:getAppliedItemsCount()-1 do
                local item=row:getAppliedItem(j)
                local take=consume and removal(line,item)
                local put=create and addition(line:getCreateToItemScript(),item)
                if consume and not take or create and not put then return false end
                local unseal=line:isKeep() and line:hasFlag(InputFlag.Unseal) and item:getFluidContainer()
                if unseal and (not api.writableFluid(unseal) or unseal.entity~=item) then return false end
                local wear=retainedWear(line)
                if wear and (item.family~='normal' or not api.editablePreview(item)
                    or actor and not api.isPreviewActor(actor)) then return false end
                if take or put or unseal or wear then
                    steps[#steps+1]={item=item,row=row,take=take,put=put,unseal=unseal,wear=wear}
                end
            end
        end
    end
    for _,step in ipairs(steps) do
        local row,item,take,put=step.row,step.item,step.take,step.put
        if take then
            if commit then removeContents(row,item,take) else row[take.field]=take.amount end
            if not row.line:isDestroy() then
                local left=take.vessel and take.vessel:getAmount() or item:getCurrentUses()
                row:setMoveToOutputs(left<row.line:getAmount())
            end
        end
        if put then row[put.field]=commit and fill(put) or put.amount end
        if commit and step.unseal then step.unseal:unseal() end
    end
    if not commit then return true end
    if not api.consumePreviews(d.inputs) then return false end
    for _,step in ipairs(steps) do
        if step.wear and api.editablePreview(step.item) then
            local rank=actor and (d.recipe:getHighestRelevantSkillLevel(actor)+step.item:getMaintenanceMod(actor)) or 0
            step.item:damageCheck(rank,step.wear,false)
        end
    end
    return true
end
local function inherit(d,out,v)
    local function first(flag) return d:getFirstInputItemWithFlag(flag) end
    local source=first(InputFlag.InheritColor)
    if source then
        local c=source:getColor()
        v:setColorRed(c.r) v:setColorGreen(c.g) v:setColorBlue(c.b)
        v:setColor(Color.new(c.r,c.g,c.b))
        v:setCustomColor(true)
    end
    source=first(InputFlag.InheritModelVariation)
    if source then
        v:setModelIndex(source:getModelIndex())
        local a,b=source:getVisual(),v:getVisual()
        if a and b then b:setTextureChoice(a:getTextureChoice() or -1) end
        v:synchWithVisual()
    end
    source=first(InputFlag.InheritCondition)
    if source and not v:hasTag(ItemTag.DONT_INHERIT_CONDITION) and not out:hasFlag(OutputFlag.DontInheritCondition) then
        v:setConditionFrom(source)
        v:setHaveBeenRepaired(source:getHaveBeenRepaired())
    end
    source=first(InputFlag.InheritUses)
    if source then
        local device=v.family=='radio' and v:getDeviceData()
        if device then
            device:setPower(v:getCurrentUsesFloat())
            device:setHasBattery(true)
        else v:setCurrentUsesFrom(source) end
    end
    source=first(InputFlag.InheritFavorite)
    if source then v:setFavorite(source:isFavorite()) end
    source=first(InputFlag.CopyClothing)
    if source then v:copyClothing(source) end
    source=first(InputFlag.InheritWeight)
    if source and v.setWeight and v.setActualWeight then
        v:setWeight(float(source:getWeight()/2))
        v:setActualWeight(float(source:getActualWeight()/2))
    end
    source=first(InputFlag.InheritName)
    if source then v:setName(source:getDisplayName()) v:setCustomName(true) end
    if not v:IsFood() then return end
    source=first(InputFlag.InheritFreezingTime)
    if source and source:IsFood() then v:copyFrozenFrom(source) end
    source=first(InputFlag.InheritFood)
    if source and source:IsFood() then v:copyFoodFromSplit(source,out:getIntAmount()) end
    source=first(InputFlag.InheritCooked)
    if source and source:IsFood() then v:copyCookedBurntFrom(source) end
    local candidates=d:getAllInputItemsWithFlag(InputFlag.InheritFoodAge)
    local age,oldest=0
    for i=0,candidates:size()-1 do
        local food=candidates:get(i)
        if food:IsFood() and food:getAge()>age then oldest,age=food,food:getAge() end
    end
    if oldest then v:copyAgeFrom(oldest) end
end
local function createItem(d,row,script,pending)
    local line=row.line
    if missed(line) then return true end
    local v=InventoryItemFactory.CreateItem(script:getFullName())
    if not api.editablePreview(v) or v:getWorldItem() or v:getContainer() or api.inResource(v) then return false end
    if line:hasFlag(OutputFlag.HasOneUse) then v:setCurrentUses(1) end
    if line:hasFlag(OutputFlag.HasNoUses) or line:hasFlag(OutputFlag.SetActivated) then v:setCurrentUses(0) end
    local record={row=row,item=v,equip=line:hasFlag(OutputFlag.EquipSecondary)}
    if line:hasCreateToItem() then
        local step=addition(line:getCreateToItemScript(),v)
        if step then record.field,record.amount=step.field,fill(step) end
    end
    inherit(d,line,v)
    pending[#pending+1]=record
    return true
end
local function outputCount(d,line,commit)
    if line:getIntAmount()<=0 then return 0 end
    if not line:isVariableAmount() then return line:getIntAmount() end
    local ratio=commit and d.target or d:getCalculatedVariableInputRatio()
    return math.min(math.ceil(float(line:getAmount()*ratio)),line:getIntMaxAmount())
end
local function resolveOutputs(self,resources)
    self.toOutput:clear()
    local inSlots=resources and not resources:isEmpty()
    if not self.recipe or inSlots and not self.outResources or not inSlots and not self.outItems then return false end
    for i=0,self.outputs:size()-1 do
        local row=self.outputs:get(i)
        if active(row.line,self.mode) then
            if inSlots and (row.line:getResourceType()~=ResourceType.Item or row.line:getChance()~=1
                or row.line:isVariableAmount() or row.line:hasCreateToItem()) then
                self.toOutput:clear()
                return false
            end
            local script=row.line:getItem(self)
            local n=outputCount(self,row.line,false)
            if not script or n<1 then self.toOutput:clear() return false end
            for j=1,n do self.toOutput:addItem(script) end
        end
    end
    if inSlots then return api.distributeCraftResources(self.toOutput,resources,false) end
    return true
end
function data:canCreateOutputs(resources)
    if not self.matched and not self.consumed then return false end
    self.matched=false
    local can=api.stationFlow(self,resources,true,false)
    if can~=nil then return can end
    return resolveOutputs(self,resources)
end
local function stageOutputs(self)
    local pending={}
    if self.recipe:hasTag('RemoveResultItems') then return pending end
    for i=0,self.outputs:size()-1 do
        local row=self.outputs:get(i)
        if active(row.line,self.mode) then
            local script=row.line:getItem(self)
            if not script then return false end
            for n=1,outputCount(self,row.line,true) do
                if not createItem(self,row,script,pending) then self.toOutput:clear() return false end
            end
        end
    end
    return pending
end
local function finishOutputs(self,resources,pending,character)
    self.toOutput:clear()
    for i=0,self.outputs:size()-1 do self.outputs:get(i):softResetOutput() end
    for _,p in ipairs(pending) do
        p.row:addAppliedItem(p.item)
        if p.field then p.row[p.field]=p.amount end
        self.toOutput:addItem(p.item)
    end
    if resources and not resources:isEmpty() then
        if not api.distributeCraftResources(self.toOutput,resources,true) then
            self.toOutput:clear()
            for i=0,self.outputs:size()-1 do self.outputs:get(i):softResetOutput() end
            return false
        end
    elseif api.isPreviewActor(character) then
        local inv=character:getInventory()
        for i,p in ipairs(pending) do
            if p.equip and api.isScratchContainer(inv) and inv:getParent()==character
                and character:getInventory()==inv and not p.item:getContainer() and not p.item:getWorldItem()
                and not api.inResource(p.item) and inv:AddItem(p.item)==p.item then
                self.toOutput:setProcessed(i-1)
                if character:getPrimaryHandItem()==character:getSecondaryHandItem() then character:setPrimaryHandItem(nil) end
                if p.item:getContainer()==character:getInventory() then character:setSecondaryHandItem(p.item) end
            end
        end
    end
    return true
end
function data:createOutputs(resources,character)
    if api.pendingCraft(self) and not api.finishingCraft(self) then return false end
    if not self.consumed then return false end
    self.consumed=false
    local ok=api.stationFlow(self,resources,true,true)
    if ok~=nil then return ok end
    if not resolveOutputs(self,resources) then return false end
    local pending=stageOutputs(self)
    return pending and finishOutputs(self,resources,pending,character) or false
end
-- The VM can complete a whole-item recipe for a script-owned actor.
-- Native player inventories and resource reservations have separate owners.
local simpleFlags={ItemCount=true,Prop1=true,Prop2=true,ToolLeft=true,ToolRight=true,
    MayDegradeHeavy=true,MayDegrade=true,MayDegradeLight=true,MayDegradeVeryLight=true,DontPutBack=true,
    RecordInput=true,DontRecordInput=true,NoBrokenItems=true,HandcraftOnly=true,
    IsDamaged=true,IsUndamaged=true,AllowDestroyedItem=true,InheritFavorite=true,
    InheritColor=true,InheritCondition=true,InheritUses=true,InheritWeight=true,InheritName=true,
    InheritFood=true,InheritFoodAge=true,InheritFreezingTime=true,InheritCooked=true,
    InheritModelVariation=true,CopyClothing=true,DontInheritCondition=true,AllowFavorite=true,
    AllowFrozenItem=true,AllowRottenItem=true,IsWholeFoodItem=true,IsCookedFoodItem=true,
    IsUncookedFoodItem=true,HasOneUse=true,HasNoUses=true,SetActivated=true,EquipSecondary=true,
    ItemIsUses=true,ItemIsEnergy=true,ItemIsFluid=true,Unseal=true,IsSealed=true,IsNotSealed=true,
    IsFull=true,NotFull=true,IsEmpty=true,NotEmpty=true,IsExclusive=true,DontReplace=true}
local function simple(self,recipe)
    if not recipe or self.mode~=CraftMode.Handcraft or not self.inItems or not self.outItems
        or self.consumed or api.pendingCraft(self) or recipe:hasOnTickInputs() or recipe:hasOnTickOutputs()
        or self.inputs:isEmpty() or self.outputs:isEmpty() or self.inputs:size()~=recipe:getInputCount()
        or self.outputs:size()~=recipe:getOutputCount() then return false end
    for _,rows in ipairs({self.inputs,self.outputs}) do
        for i=0,rows:size()-1 do
            local line=rows:get(i).line
            if line:getParentRecipe()~=recipe or not active(line,self.mode)
                or line:getResourceType()~=ResourceType.Item or line:isVariableAmount()
                or line:getIntAmount()<1 or line:getIntAmount()%1~=0
                or line.isReplace and line:isReplace() then return false end
            for flag in pairs(line.flags) do
                if not simpleFlags[flag:name()] then return false end
            end
        end
    end
    return true
end
local function canSpend(self)
    if not api.consumePreviews(self.inputs,nil,true) then return false end
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        local line=row.line
        if row:getAppliedItemsCount()~=line:getIntAmount() then return false end
        for j=0,row:getAppliedItemsCount()-1 do
            local obj=row:getAppliedItem(j)
            local inv=obj:getContainer()
            if inv and not api.isScratchContainer(inv) or obj:IsInventoryContainer()
                or not manager.isItemValidForInputScript(line,obj,self.character)
                or line:getRelativeScale(obj:getFullType())~=1 or line:isUsesPartialItem(obj)
                or not line:isKeep() and not line:isDestroy() and (obj:IsDrainable() or obj:getCurrentUses()~=1
                    or obj:getReplaceOnUse() or obj:getFluidContainer()) then return false end
        end
    end
    return true
end
function data:perform(player,resources,items,containers)
    local recipe=self.recipe
    if not api.isPreviewActor(player) or self.character and self.character~=player
        or resources and not resources:isEmpty() or not api.craftPreviewAwards or not simple(self,recipe)
        or not api.craftPreviewAwards(recipe,player,true)
        or not manager.isValidRecipeForCharacter(recipe,player,self.monitor,containers) then return false end
    if not selectItems(self,player,nil,items,false,false,false) or not canSpend(self) then return false end
    if not self:canCreateOutputs(nil,player) then return false end
    local pending=stageOutputs(self)
    if not pending or not canSpend(self) then return false end
    for _,v in ipairs(pending) do
        if not api.editablePreview(v.item) or v.item:getContainer() or v.item:getWorldItem()
            or api.inResource(v.item) then return false end
    end
    if not api.craftPreviewAwards(recipe,player,true) or not applySelected(self,true,player) then return false end
    self:luaCallOnStart(player)
    finishOutputs(self,nil,pending,player)
    recipe:addXP(player)
    api.previewCraftHistory(player):addCraftHistoryCraftedEvent(recipe:getName())
    return true
end
local function collect(entries,dest,accept)
    dest=dest or list()
    for i=0,entries:size()-1 do
        local row=entries:get(i)
        if row.line:getResourceType()==ResourceType.Item and (not accept or accept(row.line)) then
            row:addAppliedItemsToList(dest)
        end
    end
    return dest
end
function data:getAllConsumedItems(dest,includeKeep,recorded)
    return collect(self.inputs,dest,function(line)
        return (includeKeep or not line:isKeep()) and (not recorded or line:isRecordInput())
    end)
end
function data:getAllRecordedConsumedItems(dest) return self:getAllConsumedItems(dest,false,true) end
function data:getAllKeepInputItems(dest)
    return collect(self.inputs,dest,function(line) return line:isKeep() end)
end
function data:getAllInputItems() return collect(self.inputs) end
function data:getAppliedInputItemTypes(keys)
    local all=self:getAllInputItems()
    for i=0,all:size()-1 do keys:add(all:get(i):getFullType()) end
    return keys
end
function data:getAllDestroyInputItems()
    return collect(self.inputs,nil,function(line)
        return line:getResourceType()==ResourceType.Item and line:isDestroy()
    end)
end
function data:getAllPutBackInputItems()
    return collect(self.inputs,nil,function(line) return not line:dontPutBack() end)
end
function data:getAllNotKeepInputItems() return self:getAllConsumedItems() end
function data:getAllCreatedItems(dest) return collect(self.outputs,dest) end
function data:getFirstCreatedItem()
    local items=self:getAllCreatedItems()
    if not items:isEmpty() then return items:get(0) end
end
local function asFlag(flag)
    if type(flag)=='string' then return InputFlag.valueOf(flag) end
    return flag
end
function data:getAllInputItemsWithFlag(flag)
    flag=asFlag(flag)
    return collect(self.inputs,nil,function(line) return line:hasFlag(flag) end)
end
function data:getFirstInputItemWithFlag(flag)
    local found=self:getAllInputItemsWithFlag(flag)
    if not found:isEmpty() then return found:get(0) end
end
function data:getFirstInputItemWithTag(tag)
    for i=0,self.inputs:size()-1 do
        local first=self.inputs:get(i):getFirstAppliedItem()
        if first and first:hasTag(tag) then return first end
    end
end
local function model(self,flag)
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        if row.line:hasFlag(flag) and row.last then return row.last:getStaticModel() end
    end
end
function data:getModelHandOne() return model(self,InputFlag.Prop1) end
function data:getModelHandTwo() return model(self,InputFlag.Prop2) end
function data:getFirstInputFluidWithFlag(flag)
    local key=asFlag(flag)
    for i=0,self.inputs:size()-1 do
        local child=self.inputs:get(i).line:getConsumeFromItemScript()
        if child and child:hasFlag(key) then
            local row=self:getDataForInputScript(child)
            if row and row.fluidSample then return row.fluidSample end
        end
    end
end
function data:addOverfilledResource(input,resources)
    if not self.overfilled then self.overfilled={} end
    self.overfilled[input]=resources
end
function data:collectKeepItems(dest)
    for i=0,self.inputs:size()-1 do
        local row=self.inputs:get(i)
        if row:isMoveToOutputs() and row.line:getResourceType()==ResourceType.Item then
            for j=0,row:getAppliedItemsCount()-1 do dest:addItem(row:getAppliedItem(j),true) end
        end
    end
end
function data:OnTestItem(item)
    return self.recipe~=nil and self.recipe:OnTestItem(item,self:getCharacter())
end
local calling=setmetatable({},{__mode='k'})
function api.callingRecipe(d) return calling[d]==true end
local function initLuaFunctions(d)
    if not d.recipe then return end
    local callbacks={}
    for _,key in ipairs(CraftRecipe.LuaCall.values()) do
        if d.recipe:hasLuaCall(key) then
            local path=d.recipe:getLuaCallString(key)
            if type(path)=='string' and api.scriptFunction(path) then callbacks[key]=path end
        end
    end
    return callbacks
end
local function invoke(d,key,...)
    if calling[d] then return end
    local functions=initLuaFunctions(d)
    local fn=functions and functions[key]
    if fn then
        calling[d]=true
        local ok,message=api.protectedCall(BaseCraftingLogic.callLua,fn,d,...)
        calling[d]=nil
        if not ok then error(message,0) end
    end
end
function data:luaCallOnStart(character) invoke(self,CraftRecipe.LuaCall.OnStart,character) end
function data:luaCallOnUpdate() invoke(self,CraftRecipe.LuaCall.OnUpdate) end
function data:luaCallOnCreate(character) invoke(self,CraftRecipe.LuaCall.OnCreate,character) end
function data:luaCallOnFailed() invoke(self,CraftRecipe.LuaCall.OnFailed) end
"#;
