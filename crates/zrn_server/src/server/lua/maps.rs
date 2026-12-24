//! A script sees a paper item and its private symbols, independent of any
//! client world-map window. Annotation initialization belongs to a snapshot.
use super::*;

const METHODS: &str = r#"
local api,ids,float,orderFonts=...
local function scriptMap(self) return ids[self[1]] end
local all=getScriptManager():getAllItems()
for i=0,all:size()-1 do all:get(i).getMapID=scriptMap end

-- Symbols remain local to this VM. Network authorship and the shared
-- player-map catalogue never come from this private paper view.
local function flag(value,bit,on)
    return value-value%(bit*2)+value%bit+(on and bit or 0)
end
local function toggle(key,bit)
    return function(self,on)
        assert(type(on)=='boolean')
        self[key]=flag(self[key],bit,on)
    end
end
local function unit(n) return math.max(0,math.min(1,float(n))) end
local function component(n) return math.floor(float(unit(n)*255)) end
local function clampZoom(n) return math.max(0,math.min(24,float(n))) end
local function label(s) assert(type(s)=='string' and #s<=32767); return s end
local function symbolType(name,id)
    return {name=function() return name end,ordinal=function() return id end}
end
local textType,textureType=symbolType('Text',0),symbolType('Texture',1)
local function makeSymbol(row)
    api.mapSymbols({row})
    return row
end
local base,words,icons={},{},{}
-- Detached annotation metadata may be edited and encoded, but can never
-- install a public marker or bypass the native owner and audience checks.
local network={}
local infoMT={__index=network,__metatable=false}
local infoState=setmetatable({},{__mode='k'})
WorldMapSymbolNetworkInfo={}
function WorldMapSymbolNetworkInfo.new()
    local info=setmetatable({id=0,everyone=false,faction=false,safehouse=false},infoMT)
    infoState[info]=true
    return info
end
function network:equals(other)
    if self==other then return true end
    if not infoState[other] or self.author~=other.author or self.everyone~=other.everyone
        or self.faction~=other.faction or self.safehouse~=other.safehouse then return false end
    if not self.players or not other.players then return self.players==other.players end
    if #self.players~=#other.players then return false end
    for n,name in ipairs(self.players) do if other.players[n]~=name then return false end end
    return true
end
function network:getID() return self.id end
function network:setID(id)
    assert(type(id)=='number' and id%1==0 and id>=-2147483648 and id<=2147483647,'invalid symbol id')
    self.id=id
end
function network:getAuthor() return self.author end
function network:setAuthor(name)
    assert(type(name)=='string' and name:find('%S'),'missing symbol author')
    self.author=name
end
for _,kind in ipairs({'Everyone','Faction','Safehouse'}) do
    local key=kind:lower()
    network['isVisibleTo'..kind]=function(self) return self[key] end
    network['setVisibleTo'..kind]=function(self,on) self[key]=on==true end
end
function network:getPlayerCount() return self.players and #self.players or 0 end
function network:getPlayerByIndex(index) return assert(self.players[index+1],'invalid recipient index') end
function network:hasPlayer(name)
    if self.players then for _,v in ipairs(self.players) do if v==name then return true end end end
    return false
end
function network:addPlayer(name)
    if type(name)~='string' or not name:find('%S') or self:hasPlayer(name) then return end
    self.players=self.players or {}
    self.players[#self.players+1]=name
end
function network:clearPlayers()
    if self.players then self.players={} end
end
function network:save(out)
    local n=self:getPlayerCount()
    assert(n<=127,'too many symbol recipients')
    out:putInt(self.id)
    GameWindow.WriteString(out,self.author)
    out:put((self.everyone and 1 or 0)+(self.faction and 2 or 0)+(self.safehouse and 4 or 0)+(n>0 and 8 or 0))
    if n>0 then
        out:put(n)
        for i=1,n do GameWindow.WriteString(out,self.players[i]) end
    end
end
function network:load(source,worldVersion,symbolVersion)
    local input=api.bufferCursor(source)
    local nextInfo=WorldMapSymbolNetworkInfo.new()
    nextInfo.id=input:getInt()
    nextInfo:setAuthor(GameWindow.ReadString(input))
    local flags=input:get()
    assert(flags>=0 and flags<16,'unsupported recipient flags')
    nextInfo.everyone,nextInfo.faction,nextInfo.safehouse=flags%2==1,flags%4>=2,flags%8>=4
    if flags>=8 then
        local n=input:get()
        assert(n>=0 and n*2<=input:remaining(),'invalid recipient list')
        for i=1,n do nextInfo:addPlayer(GameWindow.ReadString(input)) end
    end
    self.id,self.author,self.players=nextInfo.id,nextInfo.author,nextInfo.players or (self.players and {})
    self.everyone,self.faction,self.safehouse=nextInfo.everyone,nextInfo.faction,nextInfo.safehouse
    source:position(input:position())
end
function base:setNetworkInfo(info)
    assert(info==nil or infoState[info],'invalid symbol network metadata')
    self.networkInfo=info
end
function base:getNetworkInfo() return self.networkInfo end
function base:setPrivate() self.networkInfo=nil end
function base:isPrivate() return self.networkInfo==nil end
function base:isShared() return self.networkInfo~=nil end
local function decorate(row)
    for name,method in pairs(base) do row[name]=method end
    for name,method in pairs(row[14] and words or icons) do row[name]=method end
    return row
end
function base:isUserDefined() return self.userDefined~=false end
function base:setUserDefined(on) self.userDefined=on==true end
function base:setAnchor(x,y) self[3],self[4]=unit(x),unit(y) end
function base:setPosition(x,y) self[1],self[2]=float(x),float(y) end
function base:setRotation(degrees)
    local turns=float(math.abs(float(degrees))/360)%1
    self[6]=float((degrees<0 and float(1-turns) or turns)*360)
end
function base:getRotation() return self[6] end
local function angle(self)
    local rotation=self:getRotation()
    if rotation>0 and rotation<360 then return float(rotation*float(math.pi/180)) end
    return 0
end
function base:getCosA() return math.cos(angle(self)) end
function base:getSinA() return math.sin(angle(self)) end
base.setMatchPerspective=toggle(9,1)
base.setApplyZoom=toggle(9,2)
function base:setMinZoom(zoom) self[7]=float(zoom) end
function base:setMaxZoom(zoom) self[8]=float(zoom) end
function base:setCollide(on) self[11]=on==true end
function base:setRGBA(r,g,b,a)
    self.channels={unit(r),unit(g),unit(b),unit(a)}
    self[10]=((component(r)*256+component(g))*256+component(b))*256+component(a)
end
function base:setScale(scale) self[5]=float(scale) end
function base:setVisible(on) self.visible=on==true end
function base:isVisible(ui)
    if not self:isUserDefined() and ui and not ui:getAPI():getRenderer():getBoolean('PlaceNames') then
        return false
    end
    return self.visible~=false
end
function base:createCopy()
    local copy={visible=self.visible,userDefined=self.userDefined,width=self.width,height=self.height,
        texture=self.texture,owner=self.owner}
    if self.channels then copy.channels={unpack(self.channels)} end
    for i=1,14 do copy[i]=self[i] end
    return decorate(makeSymbol(copy))
end
function base:release()
    self[12],self[6],self.networkInfo=nil,0,nil
    self.texture,self.owner=nil,nil
end
function words:getType() return textType end
function words:setTranslatedText(value) self[12],self[13]=label(value),true end
function words:setUntranslatedText(value) self[12],self[13]=label(value),false end
function words:getTranslatedText()
    local value=self[12]
    if self[13] or type(getText)~='function' then return value end
    return getText(value) or value
end
function words:setLayerID(value)
    assert(label(value):find('%S'),'empty text layer')
    self[14]=value
end
function icons:getType() return textureType end
function icons:setSymbolID(value) self[12]=label(value) end
local symbols={}
local symbolEvents={}
IWorldMapSymbolListener=symbolEvents
for _,event in ipairs({'onAdd','onBeforeRemove','onAfterRemove','onBeforeClear','onAfterClear'}) do
    symbolEvents[event]=function(listener,row)
        local callback=listener[event]
        if callback and callback~=symbolEvents[event] then callback(listener,row) end
    end
end
local function notify(self,event,symbol)
    for _,listener in ipairs(self.listeners) do
        symbolEvents[event](listener,symbol)
    end
end
function symbols:addListener(listener) self.listeners[#self.listeners+1]=listener end
function symbols:getModificationCount() return self.revision end
function symbols:invalidateLayout() self.revision=self.revision+1 end
function symbols:isUserEditing() return self.editing==true end
function symbols:setUserEditing(on) self.editing=on==true end
function symbols:indexOf(symbol)
    for i,v in ipairs(self) do if v==symbol then return i-1 end end
    return -1
end
function symbols:addSymbol(symbol)
    if self:indexOf(symbol)>=0 then return end
    assert(#self<8192 and symbol.createCopy==base.createCopy,'invalid map symbol')
    self:invalidateLayout()
    self[#self+1]=symbol
    notify(self,'onAdd',symbol)
end
local function add(self,name,translated,layer,x,y,ax,ay,scale,r,g,b,a)
    local symbol=decorate(makeSymbol({float(x),float(y),unit(ax),unit(ay),float(scale),
        0,0,24,2,0,false,label(name),translated,layer}))
    symbol:setRGBA(r,g,b,a)
    self:addSymbol(symbol)
    return symbol
end
function symbols:addText(name,translated,layer,...)
    if not layer or not layer:find('%S') then layer='text-note' end
    return add(self,name,translated==true,label(layer),...)
end
function symbols:addTranslatedText(name,layer,x,y,r,g,b,a)
    return self:addText(name,true,layer,x,y,0,0,0.666,r,g,b,a)
end
function symbols:addUntranslatedText(name,layer,x,y,r,g,b,a)
    return self:addText(name,false,layer,x,y,0,0,0.666,r,g,b,a)
end
function symbols:addTexture(id,x,y,...)
    if select('#',...)==4 then return add(self,id,false,nil,x,y,0,0,0.666,...) end
    return add(self,id,false,nil,x,y,...)
end
function symbols:removeSymbolByIndex(index)
    local symbol=assert(self[index+1],'invalid symbol index')
    self:invalidateLayout()
    notify(self,'onBeforeRemove',symbol)
    table.remove(self,index+1)
    notify(self,'onAfterRemove',symbol)
    symbol:release()
end
function symbols:removeSymbol(symbol)
    local index=self:indexOf(symbol)
    if index>=0 then self:removeSymbolByIndex(index) end
end
function symbols:clear()
    self:invalidateLayout()
    notify(self,'onBeforeClear')
    for i=#self,1,-1 do self[i]:release(); self[i]=nil end
    notify(self,'onAfterClear')
end
local function clearType(self,user)
    for i=#self,1,-1 do
        if self[i]:isUserDefined()==user then self:removeSymbolByIndex(i-1) end
    end
end
function symbols:clearDefaultAnnotations() clearType(self,false) end
function symbols:clearUserAnnotations() clearType(self,true) end
local paperOwners=setmetatable({},{__mode='kv'})
function api.hasMapSymbols(rows)
    local item=paperOwners[rows]
    return item==true or item~=nil and item.entries==rows and api.editablePreview(item) and not api.inResource(item)
end
local function bindSymbols(rows,item)
    paperOwners[rows]=item or true
    for name,fn in pairs(symbols) do rows[name]=fn end
    rows.listeners,rows.revision={},0
    for _,row in ipairs(rows) do
        decorate(row)
        row:setRotation(row[6])
    end
    return rows
end
do
    local entries,index={},{}
    local defs={}
    MapSymbolDefinitions={}
    function MapSymbolDefinitions.getInstance() return defs end
    function MapSymbolDefinitions.Reset() entries,index={},{} end
    local definition={}
    MapSymbolDefinitions.MapSymbolDefinition=definition
    function definition:getId() return self.id end
    function definition:getTexturePath() return self.path end
    function definition:getWidth() return self.w end
    function definition:getHeight() return self.h end
    function definition:getTab() return self.tab end
    function defs:addTexture(id,path,w,h,tab)
        -- The server has no texture cache. Explicit logical sizes take precedence.
        if h==nil then tab,w,h=w,18,18 end
        local entry=setmetatable({id=id,path=path,w=w,h=h,tab=tab},{__index=definition})
        entries[#entries+1]=entry
        index[id]=entry
    end
    function defs:getSymbolCount() return #entries end
    function defs:getSymbolByIndex(i) return (assert(entries[i+1],'invalid map symbol index')) end
    function defs:getSymbolById(id) return index[id] end
    local boxes={}
    WorldMapSymbolCollisions={}
    function WorldMapSymbolCollisions.new() return setmetatable({},{__index=boxes}) end
    function boxes:isCollision(a,b)
        local x=self[a+1]
        if b==nil then
for i=0,#self-1 do if a~=i and self:isCollision(a,i) then return true end end
return false
        end
        local y=self[b+1]
        return x[5] and y[5] and x[1]<y[3] and x[3]>y[1] and x[2]<y[4] and x[4]>y[2]
    end
    function boxes:addBox(x,y,w,h,enabled)
        local n=#self
        self[n+1]={x,y,float(x+w),float(y+h),enabled}
        if not enabled or not self:isCollision(n) then return false end
        local cx,cy=float(x+w/2),float(y+h/2)
        -- The lower bound is asymmetric in the pinned layout data.
        self[n+1]={float(cx-4),float(cy-4),float(cx+4),float(cy-2),true}
        return true
    end
    function base:getDisplayScale(ui)
        local scale=self[5]>0 and self[5] or 1
        if not self:isApplyZoom() then return scale end
        if not ui.getSymbolsLayoutData then
local zoom=self:getLayoutWorldScale(ui)
if ui.symbolsRenderData.miniMapSymbols then return math.min(zoom,1) end
return float(zoom*scale)
        end
        local data=ui:getSymbolsLayoutData()
        if data:getMiniMapSymbols() then return math.min(data:getWorldScale(),1) end
        return float(data:getWorldScale()*scale)
    end
    function base:hasCustomColor() return true end
    function words:hasCustomColor() return (self.channels and self.channels[4] or self[10]%256)>0 end
    function words:getStyleLayer(ui)
        return ui:getAPI():getStyle():getTextStyleLayerOrDefault(self:getLayerID())
    end
    function words:getFont(ui) return self:getStyleLayer(ui):getFont() end
    function words:getDisplayScale(ui)
        local layer=ui.getAPI and self:getStyleLayer(ui) or ui.symbolsLayoutData:getLayout(self).textLayout.textLayer
        local scale=layer:calculateScale(ui)
        if self[5]>0 then scale=float(scale*self[5]) end
        if self:isApplyZoom() then
scale=float(scale*(ui.getAPI and ui:getSymbolsLayoutData():getWorldScale() or self:getLayoutWorldScale(ui)))
        end
        return scale
    end
    function words:isVisible(ui)
        if ui and ui.getSymbolsLayoutData and ui:getSymbolsLayoutData():getMiniMapSymbols() then return false end
        return base.isVisible(self,ui)
    end
    function icons:checkTexture()
        local def=defs:getSymbolById(self:getSymbolID())
        self.width,self.height=def and def:getWidth() or 18,def and def:getHeight() or 18
    end
    local function layoutOf(ui)
        if ui.getSymbolsLayoutData then return ui:getSymbolsLayoutData() end
        return ui.symbolsLayoutData
    end
    function base:isAuthorLocalPlayer() error('not client') end
    function base:getLayoutWorldScale(drawer) return drawer.worldScale end
    function base:widthScaled(ui) return float((self.width or 0)*self:getDisplayScale(ui)) end
    function base:heightScaled(ui) return float((self.height or 0)*self:getDisplayScale(ui)) end
    function base:layout(ui,collisions,rox,roy,data)
        local view=ui:getAPI()
        local w,h=self:widthScaled(ui),self:heightScaled(ui)
        data.x=float(float(view:worldToUIX(self[1],self[2])-rox)-float(w*self[3]))
        data.y=float(float(view:worldToUIY(self[1],self[2])-roy)-float(h*self[4]))
        data.collided=collisions:addBox(data.x,data.y,w,h,self[11])
    end
    function base:isOnScreen(ui)
        local data=ui:getSymbolsLayoutData():getLayout(self)
        local x,y=float(ui:getAPI():worldOriginX()+data.x),float(ui:getAPI():worldOriginY()+data.y)
        return x+self:widthScaled(ui)>0 and x<ui:getWidth() and y+self:heightScaled(ui)>0 and y<ui:getHeight()
    end
    function base.getAbsolutePosition(x,y,ox,oy,c,s,sx,sy,out)
        x,y=x*sx,y*sy
        return out:set(ox+x*c+y*s,oy-x*s+y*c)
    end
    function base:toLocalCoordinates(x,y,c,s,sx,sy,out)
        return out:set(float(self.width*self[3])+(x*c-y*s)/sx,float(self.height*self[4])+(x*s+y*c)/sy)
    end
    function base:worldToUI(ui,p)
        local view=ui.getAPI and ui:getAPI() or ui
        local x,y=float(p.x),float(p.y)
        p:set(view:worldToUIX(x,y),view:worldToUIY(x,y))
    end
    function base:getOutlinePoints(ui,lt,rt,rb,lb)
        local view=ui.getAPI and ui:getAPI()
        local rox=view and view:worldOriginX() or ui.worldOriginUiX
        local roy=view and view:worldOriginY() or ui.worldOriginUiY
        local data=layoutOf(ui):getLayout(self)
        local scale=self:getDisplayScale(ui)
        local w,h=self.width,self.height
        local left,top=-float(w*self[3]),-float(h*self[4])
        local right,bottom=float(w*float(1-self[3])),float(h*float(1-self[4]))
        local ox,oy=float(float(rox+data.x)-float(left*scale)),float(float(roy+data.y)-float(top*scale))
        if self:isMatchPerspective() then
scale=float(scale/(view and layoutOf(ui):getWorldScale() or self:getLayoutWorldScale(ui)))
ox,oy=self[1],self[2]
        end
        local c,s=self:getCosA(),self:getSinA()
        local function corner(x,y,point)
base.getAbsolutePosition(x,y,ox,oy,c,s,scale,scale,point)
if self:isMatchPerspective() then self:worldToUI(ui,point) end
        end
        corner(left,top,lt)
        corner(right,top,rt)
        corner(right,bottom,rb)
        corner(left,bottom,lb)
    end
    function base:getColor(drawer,out)
        if self:isUserDefined() and self:isPrivate() and drawer.renderer:isDimUnsharedSymbols() then
return out:set(0.25,0.25,0.25,0.5)
        end
        local function channel(i)
if self.channels then return self.channels[i] end
return float(math.floor(self[10]/256^(4-i))%256/255)
        end
        local alpha=channel(4)
        local zoom=drawer.zoomF
        if self[7]>zoom or self[8]<zoom then
if drawer.symbolsRenderData.mapEditor or drawer.symbolsRenderData.userEditing and self:isUserDefined() then alpha=0.25
else
    local delta=self[8]<zoom and zoom-self[8] or self[7]-zoom
    alpha=float(1-math.min(delta,0.5)/0.5)
end
        end
        return out:set(channel(1),channel(2),channel(3),alpha)
    end
    local function textData(self,ui)
        local text=layoutOf(ui):getLayout(self).textLayout
        if ui.getAPI then text:set(self:getTranslatedText(),self:getStyleLayer(ui)) end
        return text
    end
    function words:widthScaled(ui)
        if ui.getAPI then self.width=textData(self,ui):getMaxLineLength() end
        return base.widthScaled(self,ui)
    end
    function words:heightScaled(ui)
        if ui.getAPI then
local data=textData(self,ui)
self.height=data.numLines*TextLayout.fontHeight(data.textLayer)
        end
        return base.heightScaled(self,ui)
    end
    function words:layout(ui,collisions,rox,roy,data)
        textData(self,ui)
        base.layout(self,ui,collisions,rox,roy,data)
    end
    function icons:layout(ui,collisions,rox,roy,data)
        self:checkTexture()
        base.layout(self,ui,collisions,rox,roy,data)
    end
    function words.getSdfThreshold(c,s,scale)
        if type(c)=='table' then return words.getSdfThreshold(c:getCosA(),c:getSinA(),c:getDisplayScale(s)) end
        local a=base.getAbsolutePosition(-5,0,0,0,c,s,scale,scale,DoublePointPool.alloc())
        local b=base.getAbsolutePosition(5,0,0,0,c,s,scale,scale,DoublePointPool.alloc())
        local distance=math.sqrt((a.x-b.x)^2+(a.y-b.y)^2)
        DoublePointPool.release(a)
        DoublePointPool.release(b)
        return float(0.125/(distance/10))
    end
    function symbols:isSymbolVisible(ui,row)
        return row:widthScaled(ui)>=10 and row:heightScaled(ui)>=10 and row:isVisible(ui)
    end
    local function contains(x,y,a,b,c)
        local function cross(p,q)
return (float(q.x)-float(p.x))*(y-float(p.y))-(float(q.y)-float(p.y))*(x-float(p.x))
        end
        local u,v,w=cross(a,b),cross(b,c),cross(c,a)
        return u+v+w~=0 and (u>=0 and v>=0 and w>=0 or u<=0 and v<=0 and w<=0)
    end
    function symbols:hitTest(ui,x,y)
        ui:checkSymbolsLayout()
        local lt,rt,rb,lb=DoublePointPool.alloc(),DoublePointPool.alloc(),DoublePointPool.alloc(),DoublePointPool.alloc()
        local ok,result=api.protectedCall(function()
local nearest,dist=-1,100
for i,row in ipairs(self) do
    if self:isSymbolVisible(ui,row) and (row:isUserDefined() or ui:isMapEditor()) then
        local data=ui:getSymbolsLayoutData():getLayout(row)
        if data.collided then
            local cx,cy=data.x+row:widthScaled(ui)/2+1.5,data.y+row:heightScaled(ui)/2+1.5
            local d=float((x-cx)^2+(y-cy)^2)
            if d<dist then nearest,dist=i-1,d end
        end
        row:getOutlinePoints(ui,lt,rt,rb,lb)
        if contains(x,y,lt,rt,rb) or contains(x,y,lt,rb,lb) then return i-1 end
    end
end
return nearest
        end)
        DoublePointPool.release(lt)
        DoublePointPool.release(rt)
        DoublePointPool.release(rb)
        DoublePointPool.release(lb)
        if not ok then error(result,0) end
        return result
    end
    local function newSymbol(owner,layer)
        local row=decorate(makeSymbol({0,0,0,0,float(0.666),0,0,24,2,0,false,nil,false,layer}))
        row.owner,row.width,row.height=owner,0,0
        return row
    end
    WorldMapBaseSymbol=base
    WorldMapTextSymbol=words
    WorldMapTextureSymbol=icons
    function base.new(owner) return newSymbol(owner,nil) end
    function icons.new(owner) return newSymbol(owner,nil) end
    function words.new(owner) return newSymbol(owner,'text-note') end
    words.DEFAULT_LAYER,words.DEFAULT_FONT_LINEHEIGHT='text-note',40
    base.DEFAULT_SCALE,base.DEFAULT_MIN_ZOOM,base.DEFAULT_MAX_ZOOM=float(0.666),0,24
    function symbols:isEditingSharedSymbolSettings(ui)
        return self:isUserEditing() and ui:getAPI():getRenderer():isDimUnsharedSymbols()
    end
    WorldMapSymbols={}
    function WorldMapSymbols.getDefaultTextLayerID() return 'text-note' end
    function WorldMapSymbols.new()
        local rows={}
        api.mapSymbols(rows)
        return bindSymbols(rows)
    end
end
-- Versioned annotation views observe the same detached paper as the item.
-- The wrappers can never publish a shared marker or set an authenticated author.
do
    local collection,common,txt,pic,listener={},{},{},{},{}
    local links=setmetatable({},{__mode='k'})
    local function member(self)
        local rec=assert(links[self],'released map symbol')
        return rec.symbol,rec.owner
    end
    local function typed(base)
        setmetatable(base,{__index=common})
        return {__index=base,__metatable=false}
    end
    local textView,iconView=typed(txt),typed(pic)
    local legacyText,legacyIcon={},{}
    local function wrap(owner,symbol)
        local isText=symbol[14]~=nil
        local mt=isText and textView or iconView
        if owner.legacy then mt=isText and legacyText or legacyIcon end
        local v=setmetatable({},mt)
        links[v]={owner=owner,symbol=symbol}
        return v
    end
    function listener:indexOf(row) return self.owner.paper:indexOf(row) end
    function listener:onAdd(row)
        local i=self:indexOf(row)
        assert(i>=0,'missing annotation')
        table.insert(self.owner.views,i+1,wrap(self.owner,row))
    end
    function listener:onBeforeRemove(row)
        local old=table.remove(self.owner.views,self:indexOf(row)+1)
        links[old]=nil
    end
    function listener:onAfterClear() self.owner:reinit() end
    function collection:reinit()
        for _,v in ipairs(self.views) do links[v]=nil end
        local nextViews={}
        for i,row in ipairs(self.paper) do nextViews[i]=wrap(self,row) end
        self.views=nextViews
    end
    WorldMapSymbolsV2={}
    function WorldMapSymbolsV2.new(ui,paper)
        assert(ui and paper and paper.addListener==symbols.addListener,'invalid annotation source')
        local owner=setmetatable({ui=ui,paper=paper,views={}},{__index=collection,__metatable=false})
        paper:addListener(setmetatable({owner=owner},{__index=listener,__metatable=false}))
        owner:reinit()
        return owner
    end
    function collection:getSymbolCount() return #self.views end
    function collection:getSymbolByIndex(i) return (assert(self.views[i+1],'invalid symbol index')) end
    function collection:getDefaultTextLayerID() return 'text-note' end
    collection.getDefaultLayerID=collection.getDefaultTextLayerID
    for _,name in ipairs({'addTranslatedText','addUntranslatedText'}) do
        local method=name
        collection[method]=function(self,label,layer,x,y)
if self.legacy or type(layer)~='string' then layer=self:getDefaultTextLayerID() end
local row=self.paper[method](self.paper,label,layer,x,y,1,1,1,1)
return self:getSymbolByIndex(self.paper:indexOf(row))
        end
    end
    function collection:addTexture(id,x,y)
        local row=self.paper:addTexture(id,x,y,1,1,1,1)
        return self:getSymbolByIndex(self.paper:indexOf(row))
    end
    function collection:removeSymbolByIndex(i) self.paper:removeSymbolByIndex(i) end
    function collection:removeSymbol(v)
        local row,owner=member(v)
        assert(owner==self,'foreign symbol')
        self:removeSymbolByIndex(self.paper:indexOf(row))
    end
    function collection:isUserEditing() return self.paper:isUserEditing() end
    function collection:setUserEditing(value) self.paper:setUserEditing(value) end
    function collection:clear() self.paper:clear() end
    function collection:clearUserAnnotations() self.paper:clearUserAnnotations() end
    function common:getWorldX() return member(self)[1] end
    function common:getWorldY() return member(self)[2] end
    function common:getScale() return member(self)[5] end
    function common:isText() return member(self)[14]~=nil end
    function common:isTexture() return member(self)[14]==nil end
    function common:isVisible()
        local row,owner=member(self)
        return row:isVisible(owner.ui)
    end
    function common:hasCustomColor() return self:isTexture() or self:getAlpha()>0 end
    for i,name in ipairs({'getRed','getGreen','getBlue','getAlpha'}) do
        local n=i
        common[name]=function(self)
local row=member(self)
if row.channels then return row.channels[n] end
return float(math.floor(row[10]/256^(4-n))%256/255)
        end
    end
    local function delegate(t,key,dirty)
        t[key]=function(self,...)
local row,owner=member(self)
if dirty then
    row[key](row,...)
    owner.paper:invalidateLayout()
else return row[key](row,...) end
        end
    end
    for key in ('isUserDefined setUserDefined setAnchor getAnchorX getAnchorY getRotation setRotation '..
        'isMatchPerspective setMatchPerspective isApplyZoom setApplyZoom getMinZoom setMinZoom '..
        'getMaxZoom setMaxZoom setCollide setVisible setRGBA isShared isPrivate'):gmatch('%S+') do
        delegate(common,key,false)
    end
    delegate(common,'setPosition',true)
    delegate(common,'setScale',true)
    delegate(pic,'getSymbolID',false)
    delegate(txt,'getLayerID',false)
    delegate(txt,'getUntranslatedText',false)
    delegate(txt,'getTranslatedText',false)
    delegate(txt,'setLayerID',true)
    for _,kind in ipairs({'setTranslatedText','setUntranslatedText'}) do
        local key=kind
        txt[key]=function(self,value)
if type(value)=='string' and value:find('%S') then
    local row,owner=member(self)
    row[key](row,value)
    owner.paper:invalidateLayout()
end
        end
    end
    function common:createCopy()
        local row,owner=member(self)
        local copy=row:createCopy()
        owner.paper:addSymbol(copy)
        return owner:getSymbolByIndex(owner.paper:indexOf(copy))
    end
    function common:getAuthor()
        local info=member(self):getNetworkInfo()
        if info then return info:getAuthor() end
    end
    function common:isAuthorLocalPlayer() return member(self):isAuthorLocalPlayer() end
    function common:canClientModify() return self:isPrivate() end
    for _,scope in ipairs({'Everyone','Safehouse','Faction'}) do
        local key='isVisibleTo'..scope
        common[key]=function(self)
local info=member(self):getNetworkInfo()
return info~=nil and info[key](info)
        end
    end
    function common:getVisibleToPlayerCount()
        local info=member(self):getNetworkInfo()
        return info and info:getPlayerCount() or 0
    end
    function common:getVisibleToPlayerByIndex(i)
        local info=member(self):getNetworkInfo()
        if info then return info:getPlayerByIndex(i) end
    end
    function collection:checkLayout() self.ui:checkSymbolsLayout() end
    local function origin(v,x)
        local row,owner=member(v)
        owner:checkLayout()
        local data=owner.ui:getSymbolsLayoutData():getLayout(row)
        local view=owner.ui:getAPIv1()
        if x then return float(data.x+view:worldOriginX()) end
        return float(data.y+view:worldOriginY())
    end
    function collection:hitTest(x,y)
        return self.paper:hitTest(self.ui,x,y)
    end
    function collection:isAuthorHidden(name)
        return isClient() and WorldMapClient.getInstance():isAuthorHidden(name)
    end
    function collection:setAuthorHidden(name,value)
        if isClient() then WorldMapClient.getInstance():setAuthorHidden(name,value) end
    end
    local function textLayer(view,id) return view.ui:getAPI():getStyle():getTextStyleLayerOrDefault(id) end
    function collection:getDisplayScale(id,scale,zoom)
        local view=self.ui:getAPI()
        scale=float(scale*textLayer(self,id):calculateScale(self.ui))
        if zoom then
if view:getBoolean('MiniMapSymbols') then return math.min(view:getWorldScale(),1) end
scale=float(scale*view:getWorldScale())
        end
        return scale
    end
    local function metrics(self,text,id)
        self.textLayout=self.textLayout or TextLayout.new()
        return self.textLayout:set(text,textLayer(self,id))
    end
    function collection:getTextLayoutWidth(text,id) return metrics(self,text,id):getMaxLineLength() end
    function collection:getTextLayoutHeight(text,id)
        local data=metrics(self,text,id)
        return data.numLines*TextLayout.fontHeight(data.textLayer)
    end
    function collection:reinitDefaultAnnotations()
        local item=MapItem.getSingleton()
        if item then item:clearDefaultAnnotations() end
    end
    function common:getDisplayWidth()
        local row,owner=member(self)
        owner:checkLayout()
        return row:widthScaled(owner.ui)
    end
    function common:getDisplayHeight()
        local row,owner=member(self)
        owner:checkLayout()
        return row:heightScaled(owner.ui)
    end
    function common:getDisplayX() return origin(self,true) end
    function common:getDisplayY() return origin(self,false) end
    function common:getDisplayScale()
        local row,owner=member(self)
        owner:checkLayout()
        return row:getDisplayScale(owner.ui)
    end
    function txt:getFont()
        local row,owner=member(self)
        return row:getFont(owner.ui)
    end
    -- The older API ignores font arguments and does not invalidate on scale.
    local function older(mt,specific,methods)
        local t={}
        for key in ('getWorldX getWorldY getDisplayX getDisplayY getDisplayWidth getDisplayHeight setAnchor setPosition setCollide '..
'setVisible isVisible setRGBA getRed getGreen getBlue getAlpha isText isTexture'):gmatch('%S+') do
t[key]=common[key]
        end
        delegate(t,'setScale',false)
        for key in methods:gmatch('%S+') do t[key]=specific[key] end
        mt.__index,mt.__metatable=t,false
    end
    older(legacyText,txt,'setTranslatedText setUntranslatedText getTranslatedText getUntranslatedText')
    older(legacyIcon,pic,'getSymbolID')
    WorldMapSymbolsV1={}
    function WorldMapSymbolsV1.new(ui,paper)
        local owner=WorldMapSymbolsV2.new(ui,paper)
        owner.legacy=true
        owner:reinit()
        return owner
    end
    WorldMapSymbolsAPI=collection
    function WorldMapSymbolsAPI.new() return setmetatable({},{__index=collection,__metatable=false}) end
    WorldMapSymbolsV1.WorldMapTextSymbolV1=legacyText.__index
    WorldMapSymbolsV1.WorldMapTextureSymbolV1=legacyIcon.__index
    WorldMapSymbolsV2.WorldMapTextSymbolV2=txt
    WorldMapSymbolsV2.WorldMapTextureSymbolV2=pic
    function WorldMapSymbolsV1.setExposed(exposer)
        exposer:setExposed(WorldMapSymbolsAPI)
        exposer:setExposed(WorldMapSymbolsV1)
        exposer:setExposed(legacyText.__index)
        exposer:setExposed(legacyIcon.__index)
    end
    function WorldMapSymbolsV2.setExposed(exposer)
        exposer:setExposed(WorldMapSymbolsV2)
        exposer:setExposed(txt)
        exposer:setExposed(pic)
    end
end
local function fontLookup(self)
    local fonts,seen={},{}
    for _,row in ipairs(self) do
        local layer=row[14]
        if layer and not seen[layer] then
assert(#fonts<255,'too many map layers')
seen[layer]=true
fonts[#fonts+1]=layer
        end
    end
    local ordered=orderFonts(fonts)
    for index,layer in ipairs(ordered) do seen[layer]=index-1 end
    return ordered,seen
end
local function writeSymbol(row,out,index,implicitType)
    if not implicitType then out:put(row[14] and 0 or 1) end
    for i=1,6 do out:putFloat(row[i]) end
    out:putInt(row[10])
    out:put(row[11] and 1 or 0)
    local flags=row[9]%4
    if row[7]~=0 then flags=flags+4 end
    if row[8]~=24 then flags=flags+8 end
    out:put(flags)
    if row[7]~=0 then out:putFloat(row[7]) end
    if row[8]~=24 then out:putFloat(row[8]) end
    GameWindow.WriteString(out,row[12])
    if row[14] then
        out:put(row[13] and 1 or 0)
        out:put(index[row[14]])
    end
end
local function planSymbols(self)
    local fonts,indices=fontLookup(self)
    local private={}
    for _,row in ipairs(self) do
        if row:isUserDefined() and row:isPrivate() then private[#private+1]=row end
    end
    assert(#private<=8192,'too many private map symbols')
    return fonts,indices,private
end
local function writeSymbols(out,fonts,indices,private)
    out:putShort(2)
    out:put(#fonts)
    for _,font in ipairs(fonts) do GameWindow.WriteString(out,font) end
    out:putInt(#private)
    for _,row in ipairs(private) do writeSymbol(row,out,indices) end
end
function symbols:save(out)
    writeSymbols(out,planSymbols(self))
end
local function readSymbol(input,version,fonts,knownType)
    local kind=knownType or input:get()
    assert(kind==0 or kind==1,'unknown symbol type')
    local row={}
    for i=1,5 do row[i]=float(input:getFloat()) end
    row[6]=version==2 and float(input:getFloat()) or 0
    row[10]=input:getInt()%4294967296
    row[11]=input:get()~=0
    local flags=version==2 and input:get() or 2
    assert(flags>=0 and flags<16,'unsupported map symbol flags')
    row[9]=flags%4
    row[7]=flags%8>=4 and clampZoom(input:getFloat()) or 0
    row[8]=flags%16>=8 and clampZoom(input:getFloat()) or 24
    row[12]=GameWindow.ReadString(input)
    if kind==0 then
        row[13]=input:get()~=0
        row[14]=version==2 and fonts[1+input:get()%256] or 'text-note'
    end
    decorate(makeSymbol(row))
    row:setRotation(row[6])
    return row
end
local function readSymbols(input,existing)
    local version=input:getShort()
    assert(version==1 or version==2,'unknown symbol format')
    local fonts,decoded={},{}
    if version==2 then
        for i=1,input:get()%256 do fonts[i]=GameWindow.ReadString(input) end
    end
    local n=input:getInt()
    assert(n>=0 and n+existing<=8192 and n*(version==2 and 33 or 28)<=input:remaining(),
        'invalid private map symbol count')
    for i=1,n do decoded[i]=readSymbol(input,version,fonts) end
    return decoded
end
function symbols:load(source,worldVersion)
    local input=api.bufferCursor(source)
    local rows=readSymbols(input,#self)
    for _,row in ipairs(rows) do self[#self+1]=row end
    source:position(input:position())
end
do
local save={}
SymbolSaveData={}
function SymbolSaveData.new(worldVersion,symbolsVersion)
    return setmetatable({worldVersion=worldVersion,symbolsVersion=symbolsVersion,
        fontNameToIndex=HashMap.new(),indexToFontName=HashMap.new(),fonts={},indices={}},{__index=save})
end
local function installFonts(data,fonts)
    data.fonts,data.indices=fonts,{}
    data.fontNameToIndex:clear()
    data.indexToFontName:clear()
    for i,font in ipairs(fonts) do
        data.fontNameToIndex:put(font,i-1)
        data.indexToFontName:put(i-1,font)
        data.indices[font]=i-1
    end
    return fonts
end
function save:initFontLookup(rows) return installFonts(self,fontLookup(rows)) end
function save:load(source)
    local input=api.bufferCursor(source)
    local fonts={}
    for i=1,input:get()%256 do fonts[i]=GameWindow.ReadString(input) end
    installFonts(self,fonts)
    source:position(input:position())
end
function save:save(output,rows)
    local fonts
    if rows.createCopy==base.createCopy then
        self.worldVersion,self.symbolsVersion=251,2
        fonts=installFonts(self,rows[14] and {rows[14]} or {})
    else fonts=self:initFontLookup(rows) end
    output:put(#fonts)
    for _,font in ipairs(fonts) do GameWindow.WriteString(output,font) end
end
local function saveRow(row,output,data)
    writeSymbol(row,output,data.indices,true)
end
local function loadRow(row,source,data)
    local input=api.bufferCursor(source)
    local value=readSymbol(input,data.symbolsVersion,data.fonts,row:getType():ordinal())
    for i=1,14 do row[i]=value[i] end
    row.channels,row.texture=nil,nil
    source:position(input:position())
end
words.save,icons.save,words.load,icons.load=saveRow,saveRow,loadRow,loadRow
-- This catalogue belongs to a private cell. It cannot import the host's
-- authenticated symbol store or deliver a frame on a live connection.
local servers=setmetatable({},{__mode='k'})
local attached=setmetatable({},{__mode='k'})
local server={}
WorldMapServer={SAVEFILE_VERSION=2,PACKET_AddMarker=1,PACKET_RemoveMarker=2,PACKET_AddSymbol=3,
    PACKET_RemoveSymbol=4,PACKET_ModifySymbol=5,PACKET_SetPrivateSymbol=6,PACKET_ModifySharing=7}
function WorldMapServer.new(cell)
    if cell and not api.scratchCell(cell) then return end
    local obj=setmetatable({},{__index=server})
    servers[obj]={cell=cell,rows=WorldMapSymbols.new(),byId={},nextId=1}
    return obj
end
WorldMapServer.instance=WorldMapServer.new()
function WorldMapServer.getInstance(cell)
    if not cell then return WorldMapServer.instance end
    if not api.scratchCell(cell) then return end
    if not attached[cell] then attached[cell]=WorldMapServer.new(cell) end
    return attached[cell]
end
local function catalog(self)
    local state=assert(servers[self],'invalid map server')
    assert(not state.cell or api.scratchCell(state.cell),'disposed map cell')
    return state
end
local function connectionName(state,connection)
    if not state.cell or not api.privateRoleConnection(connection) then return end
    local player=connection:getPlayerAt(0)
    if not api.isPreviewPlayer(player) or player:getCell()~=state.cell then return end
    local name=connection:getUserName()
    if name and name==player:getUsername() then return name end
end
function server:canClientModify(info,connection)
    local name=connectionName(catalog(self),connection)
    return name~=nil and infoState[info]==true and info:getAuthor()==name
end
local function visible(info,name)
    if not name then return false end
    local author=info:getAuthor()
    return name==author or info:isVisibleToEveryone() or info:hasPlayer(name)
        or info:isVisibleToFaction() and GameServer.isInSameFaction(name,author)
        or info:isVisibleToSafehouse() and SafeHouse.isInSameSafehouse(name,author)
end
local function addRow(state,row,info)
    assert(#state.rows<8192 and state.nextId<=2147483647,'shared map full')
    info:setID(state.nextId)
    state.byId[state.nextId]=row
    state.nextId=state.nextId+1
    row.owner=state.rows
    row:setNetworkInfo(info)
    state.rows:addSymbol(row)
end
local function writeRows(out,rows)
    local data=SymbolSaveData.new(251,2)
    data:save(out,rows)
    out:putInt(#rows)
    for _,row in ipairs(rows) do
        row:getNetworkInfo():save(out)
        writeSymbol(row,out,data.indices)
    end
end
function server:sendRequestData(out,connection)
    local state=catalog(self)
    if not connection then return writeRows(out,state.rows) end
    local name=assert(connectionName(state,connection),'invalid map viewer')
    local rows={}
    for _,row in ipairs(state.rows) do
        if visible(row:getNetworkInfo(),name) then rows[#rows+1]=row end
    end
    writeRows(out,rows)
end
function server:writeSavefile(output)
    local state=catalog(self)
    if output then return writeRows(output,state.rows) end
    local out=api.itemBuffer()
    out:put(87):put(77):put(83):put(89):putInt(251):putInt(2)
    writeRows(out,state.rows)
    state.image=out:flip():asReadOnlyBuffer()
    return state.image:asReadOnlyBuffer()
end
function server:readSavefile(source,worldVersion,symbolsVersion)
    local state=catalog(self)
    if not source and not state.image then return false end
    local input=api.bufferCursor(source or state.image)
    local framed=not worldVersion
    if framed then
        assert(input:get()==87 and input:get()==77 and input:get()==83 and input:get()==89,'invalid server map header')
        worldVersion,symbolsVersion=input:getInt(),input:getInt()
    end
    assert(worldVersion==251 and symbolsVersion==2,'unsupported shared map version')
    local data=SymbolSaveData.new(worldVersion,symbolsVersion)
    data:load(input)
    local n=input:getInt()
    assert(n>=0 and n+#state.rows<=8192 and n*40<=input:remaining()
        and state.nextId+n<=2147483648,'invalid shared map count')
    local plan={}
    for i=1,n do
        local info=WorldMapSymbolNetworkInfo.new()
        info:load(input,worldVersion,symbolsVersion)
        plan[i]={info=info,row=readSymbol(input,symbolsVersion,data.fonts)}
    end
    if framed then assert(input:remaining()==0,'trailing server map data') end
    for _,record in ipairs(plan) do addRow(state,record.row,record.info) end
    if source then source:position(input:position()) end
    return true
end
-- Packet 119 uses the common private queue's kind field. Only authorized
-- viewers get the body, and a sharing change revokes rows on prior viewers.
local function encoded(kind,id,row)
    local out=api.itemBuffer()
    out:put(kind)
    if kind==3 or kind==5 then
        local data=SymbolSaveData.new(251,2)
        data:save(out,row)
        if kind==5 then out:putInt(id) end
        row:getNetworkInfo():save(out)
        writeSymbol(row,out,data.indices,kind==5)
    elseif kind==4 or kind==6 then out:putInt(id) end
    return out:flip()
end
function server:sendPacket(image,info,previous,id,row)
    local state=catalog(self)
    local current=api.bufferCursor(image)
    if not state.cell or current:remaining()<1 then return end
    local kind=current:get(current:position())
    if kind<1 or kind>6 or kind>=3 and not infoState[info] then return end
    local added,removed
    api.eachInventoryConnection(state.cell,function(view,player,index)
        if index~=0 then return end
        local name=connectionName(state,view)
        if not name then return end
        local packet
        if kind<3 or visible(info,name) then
if previous and not visible(previous,name) then
    added=added or encoded(3,id,row)
    packet=added
else packet=current end
        elseif previous and visible(previous,name) then
removed=removed or encoded(4,id)
packet=removed
        end
        if packet then api.deliverPreviewFrame(state.cell,nil,0,0,'WorldMap',packet,nil,view) end
    end)
end
function server:addMarkerOnClient(symbol) self:sendPacket(encoded(1)) end
function server:removeMarkerOnClient(id) self:sendPacket(encoded(2)) end
function server:addSymbolOnClient(symbol)
    local info=symbol:getNetworkInfo()
    if info and catalog(self).byId[info:getID()]==symbol then
        self:sendPacket(encoded(3,info:getID(),symbol),info)
    end
end
function server:modifySymbolOnClient(symbol,previous)
    local info=symbol:getNetworkInfo()
    if info and catalog(self).byId[info:getID()]==symbol then
        local id=info:getID()
        self:sendPacket(encoded(5,id,symbol),info,previous,id,symbol)
    end
end
function server:removeSymbolOnClient(id)
    local row=catalog(self).byId[id]
    if row then self:sendPacket(encoded(4,id),row:getNetworkInfo()) end
end
function server:setPrivateSymbolOnClient(symbol)
    local info=symbol:getNetworkInfo()
    if info and catalog(self).byId[info:getID()]==symbol then self:sendPacket(encoded(6,info:getID()),info) end
end
local function retire(self,state,id,makePrivate)
    local row=state.byId[id]
    if makePrivate then self:setPrivateSymbolOnClient(row) else self:removeSymbolOnClient(id) end
    state.byId[id]=nil
    state.rows:removeSymbol(row)
end
function server:removeAllSymbolsForUser(name)
    local state=catalog(self)
    local ids={}
    for _,row in ipairs(state.rows) do
        local info=row:getNetworkInfo()
        if info and info:getAuthor()==name then ids[#ids+1]=info:getID() end
    end
    for _,id in ipairs(ids) do retire(self,state,id,false) end
    return #ids
end
local function validShape(row,data)
    if #data.fonts~=(row[14] and 1 or 0) or not row[12] then return false end
    for i=1,8 do
        local n=row[i]
        if n~=n or math.abs(n)==math.huge then return false end
    end
    return true
end
local function receive(self,source,connection,kind)
    local state=catalog(self)
    if not connectionName(state,connection) then return false end
    local bb=source.bb or source
    local input=api.bufferCursor(bb)
    kind=kind or input:get()
    if kind<3 or kind>7 or input:remaining()>1536 then return false end
    local data=SymbolSaveData.new(251,2)
    if kind==3 or kind==5 then data:load(input) end
    if kind==3 then
        local info=WorldMapSymbolNetworkInfo.new()
        info:load(input,251,2)
        if info:getID()~=0 or not self:canClientModify(info,connection) then return false end
        local row=readSymbol(input,2,data.fonts)
        if input:remaining()~=0 or not validShape(row,data) then return false end
        addRow(state,row,info)
        self:addSymbolOnClient(row)
    else
        local id=input:getInt()
        local row=state.byId[id]
        local info=row and row:getNetworkInfo()
        if not info or not self:canClientModify(info,connection) then return false end
        if kind==4 or kind==6 then
if input:remaining()~=0 then return false end
retire(self,state,id,kind==6)
        elseif kind==5 then
local updated=readSymbol(input,2,data.fonts,row:getType():ordinal())
if input:remaining()~=0 or not validShape(updated,data) then return false end
for i=1,14 do row[i]=updated[i] end
row.channels,row.texture=nil,nil
state.rows:invalidateLayout()
self:modifySymbolOnClient(row)
        else
local changed=WorldMapSymbolNetworkInfo.new()
changed:load(input,251,2)
if input:remaining()~=0 or changed:getID()~=id or not self:canClientModify(changed,connection) then return false end
row:setNetworkInfo(changed)
self:modifySymbolOnClient(row,info)
        end
    end
    bb:position(input:position())
    return true
end
function server:receive(source,connection) return receive(self,source,connection) end
for _,name in ipairs({'AddSymbol','RemoveSymbol','ModifySymbol','SetPrivateSymbol','ModifySharing'}) do
    local code=WorldMapServer['PACKET_'..name]
    server['receive'..name]=function(self,source,connection)
        return receive(self,source,connection,code)
    end
end
end
local function saveData(self,output)
    GameWindow.WriteString(output,self.mapID)
    self.entries:save(output)
end
api.writeMapItem=saveData
function api.readMapItem(input,target)
    if target then assert(type(target.entries)=='table','expected a bound map') end
    assert(input:getShort(input:position())>=0,'invalid map identifier length')
    local id=GameWindow.ReadString(input)
    local rows=readSymbols(input,target and #target.entries or 0)
    return function(item)
        assert(item.entries and #item.entries+#rows<=8192,'too many private map symbols')
        for _,row in ipairs(rows) do item.entries[#item.entries+1]=row end
        item.mapID,item.symbols=id,#item.entries
    end
end
local function loadData(self,source,worldVersion)
    local input=api.bufferCursor(source)
    local apply=api.readMapItem(input,self)
    apply(self)
    source:position(input:position())
end
local function setID(self,id)
    assert(id==nil or type(id)=='string' and #id<=32767)
    self.mapID=id
end
local function mediaId(self)
    return self:getStashMap() or self:getMapID()
end
local function stash(self) return self.stash end
local function setStash(self,value)
    assert(value==nil or type(value)=='string')
    self.stash=value
end
local function check(self)
    if self.annotationsLoaded then return false end
    self.annotationsLoaded=true
    return true
end
local function clear(self)
    self.annotationsLoaded=false
    self.entries:clearDefaultAnnotations()
end
local function bindMap(item)
    item.getMediaId=mediaId
    item.setMapID=setID
    item.getStashMap,item.setStashMap=stash,setStash
    if item.mapMedia~=item.mapID then item.stash=item.mapMedia end
    item.checkDefaultAnnotationsLoaded=check
    item.clearDefaultAnnotations=clear
    item.saveData,item.loadData=saveData,loadData
    bindSymbols(item.entries,item)
    return item
end
function api.mapRows(rows)
    for _,item in ipairs(rows) do
        if item.mapID then bindMap(item) end
    end
end
-- This reference map has no inventory identity and cannot be inserted
-- into a container. It lives only as long as the requesting VM.
MapItem={}
local function referenceMap(self) return self.entries~=nil end
function MapItem.new(module,name,kind,spec)
    local item=api.constructLeaf(module,name,kind,spec)
    item.family,item.IsMap,item.entries,item.symbols='map',referenceMap,{},0
    item:setItemType(ItemType.MAP)
    api.mapSymbols(item.entries)
    return bindMap(item)
end
function MapItem.getSingleton()
    if not MapItem.worldMapInstance then
        local script=getScriptManager():FindItem('Base.Map')
        if not script then return end
        local item=api.itemSnapshot({[1]=0,[2]=script[1],[3]='WorldMap',[5]=10,[6]=10,
[7]=1,[8]=1,[9]=false,[10]=false,[19]='World Map',entries={},symbols=0,
IsMap=referenceMap,family='map',hidden=false,repairs=0,itemCount=1})
        api.mapSymbols(item.entries)
        MapItem.worldMapInstance=bindMap(item)
        paperOwners[item.entries]=true
    end
    return MapItem.worldMapInstance
end
function MapItem.Reset()
    local item=MapItem.worldMapInstance
    if item then item.entries:clear(); paperOwners[item.entries]=nil; MapItem.worldMapInstance=nil end
end
-- The detached grid owns the possible, queued and read lists. Rebuilding
-- the script catalogue after a metadata load must not respawn used maps.
do
    local registry=StashSystem
    local descriptions
    local methods,container,annotation={},{},{}
    local stashMT={__index=methods,__metatable=false}
    local containerMT={__index=container,__metatable=false}
    local annotationMT={__index=annotation,__metatable=false}
    local function word(row,key)
        local v=rawget(row,key)
        if type(v)=='string' then return label(v) end
    end
    local function number(row,key,fallback)
        local v=rawget(row,key)
        if type(v)~='number' then return fallback or 0 end
        local n=float(v)
        assert(n==n and math.abs(n)<math.huge,'invalid stash coordinate')
        return n
    end
    local function integer(row,key)
        local n=math.modf(number(row,key))
        assert(n>=-2147483648 and n<=2147483647,'stash field out of range')
        return n
    end
    local function records(source,read)
        local rows=ArrayList.new()
        if source~=nil then
assert(type(source)=='table','stash table required')
for _,row in pairs(source) do
    assert(type(row)=='table','stash entry required')
    rows:add(read(row))
end
        end
        return rows
    end
    StashContainer={}
    function StashContainer.new(room,sprite,kind)
        return setmetatable({room=room or 'all',containerSprite=sprite,containerType=kind,
contX=-1,contY=-1,contZ=-1},containerMT)
    end
    local function readContainer(row)
        local c=StashContainer.new(word(row,'room'),word(row,'containerSprite'),word(row,'containerType'))
        c.contX,c.contY,c.contZ=integer(row,'contX'),integer(row,'contY'),integer(row,'contZ')
        c.containerItem=word(row,'containerItem')
        return c
    end
    StashAnnotation={}
    function StashAnnotation.new()
        return setmetatable({x=0,y=0,r=0,g=0,b=0,anchorX=0/0,anchorY=0/0,rotation=0},annotationMT)
    end
    function annotation:fromLua(row)
        self.symbol,self.text=word(row,'symbol'),word(row,'text')
        for _,key in ipairs({'x','y','r','g','b'}) do self[key]=number(row,key) end
        for _,key in ipairs({'anchorX','anchorY','rotation'}) do self[key]=number(row,key,0/0) end
    end
    local function readAnnotation(row)
        local a=StashAnnotation.new()
        a:fromLua(row)
        return a
    end
    Stash={}
    function Stash.new(name)
        return setmetatable({name=label(name),minDayToSpawn=-1,maxDayToSpawn=-1},stashMT)
    end
    function methods:getName() return self.name end
    function methods:getItem() return self.item end
    function methods:getBuildingX() return self.buildingX end
    function methods:getBuildingY() return self.buildingY end
    local ordinary=setmetatable({},{__mode='k'})
    local supported={name=true,type=true,item=true,buildingX=true,buildingY=true,spawnTable=true,
        customName=true,zombies=true,barricades=true,spawnOnlyOnZed=true,daysToSpawn=true,
        containers=true,annotations=true}
    local function readDescription(d,row,possible)
        ordinary[d]=true
        for key in pairs(row) do if not supported[key] then ordinary[d]=nil break end end
        d.type,d.item=word(row,'type'),word(row,'item')
        d.buildingX,d.buildingY=integer(row,'buildingX'),integer(row,'buildingY')
        d.spawnTable=word(row,'spawnTable')
        local custom=word(row,'customName')
        d.customName=custom and getText(custom)
        d.zombies,d.barricades=integer(row,'zombies'),integer(row,'barricades')
        d.spawnOnlyOnZed=rawget(row,'spawnOnlyOnZed')==true
        local days=word(row,'daysToSpawn')
        if days then
local lo,hi=days:match('^(%d+)%-(%d+)$')
d.minDayToSpawn=assert(tonumber(lo or days),'invalid stash spawn day')
d.maxDayToSpawn=tonumber(hi) or -1
        end
        if rawget(row,'containers') then d.containers=records(row.containers,readContainer) end
        if d.type=='Map' and rawget(row,'annotations') then d.annotations=records(row.annotations,readAnnotation) end
        possible:add(StashBuilding.new(d.name,d.buildingX,d.buildingY))
    end
    function methods:load(row) readDescription(self,row,registry.possibleStashes) end
    local function register(restore)
        local possible=ArrayList.new()
        local all=records(StashDescriptions,function(row)
local d=Stash.new(word(row,'name'))
readDescription(d,row,possible)
return d
        end)
        if not restore then registry.possibleStashes=possible end
        descriptions=all
    end
    function registry.initAllStashes() register(false) end
    function registry.init()
        if not descriptions and type(StashDescriptions)=='table' then
register(api.hasStashMetadata() or not registry.possibleStashes:isEmpty())
        end
    end
    function registry.Reset()
        descriptions=nil
        api.resetStashMetadata()
    end
    function registry.reinit()
        registry.Reset()
        registry.init()
    end
    function registry.getAllStashes() registry.init() return descriptions end
    function registry.getStash(name)
        local all=registry.getAllStashes()
        if not all or not name then return end
        for i=0,all:size()-1 do
local d=all:get(i)
if d.name==name then return d end
        end
    end
    local function mapGrid(item)
        local floor=item:getWorldItem()
        local inv=item:getOutermostContainer() or item:getContainer()
        local sq=floor and floor:getSquare() or inv and inv:getSquare()
        if sq and api.scratchSquare(sq) then return api.squareGrid(sq) end
    end
    local function onGrid(sq,grid)
        return sq and api.scratchSquare(sq) and api.squareGrid(sq)==grid
    end
    local function placeContainers(d,def,grid,loot)
        if not d.containers then return end
        local matching={}
        for i=0,d.containers:size()-1 do
local c=d.containers:get(i)
local sq
if c.room~='all' then
    for j=0,def.rooms:size()-1 do
        local room=def.rooms:get(j)
        if c.room==room.name then matching[#matching+1]=room end
    end
elseif c.contX>=0 and c.contY>=0 and c.contZ>=0 then
    sq=api.scopedSquare(def,c.contX,c.contY,c.contZ)
else sq=def:getFreeSquareInRoom() end
-- The candidate list is shared across the description's entries.
if #matching>0 then sq=matching[1+ZombRand(#matching)]:getFreeSquare() end
if onGrid(sq,grid) then
    if c.containerItem and c.containerItem~='' then
        local bag=InventoryItemFactory.CreateItem(c.containerItem)
        if not bag or not bag:IsInventoryContainer() or not api.editablePreview(bag) then return end
        local dist=loot.containers:get(bag:getType())
        if not dist and c.containerType then dist=loot.containers:get(c.containerType) end
        if dist then ItemPickerJava.rollContainerItem(bag,nil,dist) end
        ItemSpawner.spawnItem(bag,sq,0,0,0)
    elseif c.containerSprite and c.containerType then
        local obj=IsoThumpable.new(sq:getCell(),sq,c.containerSprite,false,nil)
        obj:setIsThumpable(false)
        local inv=ItemContainer.new(c.containerType,sq,obj)
        obj:setContainer(inv)
        if obj:getContainer()==inv then
            sq:AddSpecialObject(obj)
            sq:RecalcAllWithNeighbours(true)
        end
    end
end
        end
    end
    local function fillRoom(sq,def,loot)
        local room=sq:getRoom()
        if not room or sq:getBuildingDef()~=def or not room:getName() then return end
        local normal=ItemPickerJava.rooms:get(room:getName())
        local objects=sq:getObjects()
        for i=0,objects:size()-1 do
local obj=objects:get(i)
local inv=obj and obj.getContainer and obj:getContainer()
if inv and api.isScratchContainer(inv) and inv:getParent()==obj
    and inv:getSquare()==sq and loot.containers:containsKey(inv:getType()) then
    local replace=not normal or not normal.containers:containsKey(inv:getType())
    if replace then inv:clear() end
    ItemPickerJava.fillContainerType(loot,inv,'',nil)
    ItemPickerJava.updateOverlaySprite(obj)
    if replace then inv:setExplored(true) end
end
        end
    end
    function registry.doBuildingStash(def)
        if not api.detachedDefinition(def) or not def.rooms or not def.getEmptyOutside then return end
        local grid=api.definitionGrid(def)
        if not grid or grid==api.metaGrid or not def:isFullyStreamedIn() then return end
        registry.init()
        local pending=registry.buildingsToDo
        local selected={}
        for i=0,pending:size()-1 do
local entry=pending:get(i)
if entry.buildingX>def.x and entry.buildingX<def.x2
    and entry.buildingY>def.y and entry.buildingY<def.y2 then
    selected[#selected+1]=entry
end
        end
        for _,entry in ipairs(selected) do
if def:isHasBeenVisited() then pending:remove(entry)
elseif pending:contains(entry) then
    local d=registry.getStash(entry.stashName)
    local loot=d and d.spawnTable and ItemPickerJava and ItemPickerJava.rooms
        and ItemPickerJava.rooms:get(d.spawnTable)
    if d and ordinary[d] and loot and d.zombies<=0 and d.barricades<=0 then
        -- Claim before invoking fill callbacks, so a nested map read
        -- cannot roll the same building twice.
        pending:remove(entry)
        def:setAllExplored(true)
        placeContainers(d,def,grid,loot)
        for _,sq in ipairs(api.scopedBox(def,def.x-1,def.y-1,def.x2+1,def.y2+1,-32,30)) do
            if onGrid(sq,grid) then fillRoom(sq,def,loot) end
        end
    end
end
        end
    end
    function registry.prepareBuildingStash(name,grid)
        local d=registry.getStash(name)
        local read=registry.getAlreadyReadMap()
        if not d or read:contains(name) then return end
        read:add(name)
        registry.buildingsToDo:add(StashBuilding.new(name,d.buildingX,d.buildingY))
        if grid and grid~=api.metaGrid and grid.getRoomAt then
local room=grid:getRoomAt(d.buildingX,d.buildingY,0)
if room then registry.doBuildingStash(room:getBuilding()) end
        end
    end
    function api.itemMethods:doBuildingStash()
        if self.getStashMap and not api.previewSpent(self) then
registry.prepareBuildingStash(self:getStashMap(),mapGrid(self))
        end
    end
    local function mark(symbols,a,direct)
        local symbol
        if a.symbol then
local x=direct and a.anchorX==a.anchorX and a.anchorX or 0.5
local y=direct and a.anchorY==a.anchorY and a.anchorY or 0.5
symbol=symbols:addTexture(a.symbol,a.x,a.y,x,y,0.666,a.r,a.g,a.b,1)
        elseif a.text and getTextOrNull(a.text) then
symbol=symbols:addUntranslatedText(a.text,'note',a.x,a.y,a.r,a.g,a.b,1)
        elseif a.text then
symbol=symbols:addTranslatedText(a.text,'note',a.x,a.y,a.r,a.g,a.b,1)
        else return end
        if not (direct and a.symbol) and a.anchorX==a.anchorX and a.anchorY==a.anchorY then
symbol:setAnchor(a.anchorX,a.anchorY)
        end
        if a.rotation==a.rotation then symbol:setRotation(a.rotation) end
    end
        function methods:applyAnnotations(ui)
if not self.annotations then return end
local rows=ui:getSymbolsDirect()
if not rows or not api.hasMapSymbols(rows) then return end
local count=self.annotations:size()
assert(#rows+count<=8192,'too many private map symbols')
for i=0,count-1 do
    if not api.hasMapSymbols(rows) or ui:getSymbolsDirect()~=rows then return end
    mark(rows,self.annotations:get(i),true)
end
local item=paperOwners[rows]
if type(item)=='table' and item.entries==rows then item.symbols=#rows end
        end
    local function removeBuilding(d)
        local possible=registry.possibleStashes
        for i=possible:size()-1,0,-1 do
local v=possible:get(i)
if v.buildingX==d.buildingX and v.buildingY==d.buildingY then possible:remove(i) end
        end
    end
    function registry.doStashItem(d,item)
        if not api.editablePreview(item) or api.inResource(item) then return end
        if d.customName then item:setName(d.customName) end
        if d.type~='Map' then return end
        assert(item:IsMap() and item.entries and item.setStashMap,'stash requires a map')
        local symbols=item:getSymbols()
        if d.annotations then
assert(#symbols+d.annotations:size()<=8192,'too many private map symbols')
for i=0,d.annotations:size()-1 do mark(symbols,d.annotations:get(i)) end
        end
        item.symbols=#symbols
        removeBuilding(d)
        item:setStashMap(d.name)
    end
    local function eligible(d,item)
        if d.spawnOnlyOnZed then
local inv=item:getContainer()
if not inv or not api.craftBody(inv:getParent()) then return false end
        end
        local day=getGameTime():getDaysSurvived()
        return (d.minDayToSpawn<=-1 or day>=d.minDayToSpawn) and (d.maxDayToSpawn<=-1 or day<=d.maxDayToSpawn)
    end
    local offsets={[2]=15,[3]=10,[5]=-10,[6]=-20}
    function registry.checkStashItem(item)
        if not api.editablePreview(item) or api.inResource(item) then return end
        local all=registry.getAllStashes()
        local possible=registry.possibleStashes
        if not all or possible:isEmpty() then return end
        local setting=getSandboxOptions():getOptionByName('AnnotatedMapChance'):getValue()
        if setting==1 then return end
        local chance=item:getStashChance()
        if chance<=0 then chance=60 end
        if ZombRand(100)>100-chance-(offsets[setting] or 0) then return end
        local indexed,choices={},{}
        for i=0,possible:size()-1 do indexed[possible:get(i).stashName]=true end
        local grid=mapGrid(item) or getWorld():getMetaGrid()
        for i=0,all:size()-1 do
local d=all:get(i)
if indexed[d.name] and d.item==item:getFullType() and eligible(d,item) then
    local room=grid:getRoomAt(d.buildingX,d.buildingY,0)
    local building=room and room:getBuilding()
    if building and not building:isHasBeenVisited() then choices[#choices+1]=d end
end
        end
        if #choices>0 then registry.doStashItem(choices[1+ZombRand(#choices)],item) end
    end
end
-- The VM reserves logical block ranges. A range gets its own zeroed
-- byte array on first access so slices cannot see adjacent save images.
local function weakKeys() return setmetatable({},{__mode='k'}) end
local pools,blocks,saves=weakKeys(),weakKeys(),weakKeys()
local pool,block,save={},{},{}
local poolMT,blockMT,saveMT={__index=pool,__metatable=false},
    {__index=block,__metatable=false},{__index=save,__metatable=false}
local maxImage=1048576
local function checkedSize(n)
    assert(type(n)=='number' and n%1==0 and n>=0 and n<=maxImage,'save buffer allocation too large')
    return n
end
local function activeBlock(handle)
    local r=blocks[handle]
    return r and r.page and r.page.ranges==r.ranges and r or nil
end
do
    local increment=10485760
    local memory={}
    local function newBlock(size,prior)
        assert(size<=2147483647,'byte pool capacity overflow')
        return setmetatable({size=size,ranges=weakKeys(),next=prior},{__index=memory})
    end
    function memory:capacity() return self.size end
    function memory:reset()
        for lease in pairs(self.ranges) do api.releaseManagedBuffer(lease) end
        self.ranges=weakKeys()
    end
    function memory:release()
        local nextBlock=self.next
        self:reset()
        self.size,self.next,self.ranges=0,nil,nil
        return nextBlock
    end
    local free={}
    ByteBufferPooledObject={}
    local function newHandle(recycle)
        local handle=setmetatable({},blockMT)
        blocks[handle]=recycle and table.remove(free) or {size=0}
        return handle
    end
    function ByteBufferPooledObject.new() return newHandle(false) end
    ByteBufferPool={}
    function ByteBufferPool.new()
        local result=setmetatable({},poolMT)
        pools[result]={size=0,index=0,current=newBlock(increment)}
        return result
    end
    function pool:allocate(count)
        local state=assert(pools[self])
        checkedSize(count)
        if state.save then
assert(count<=maxImage-state.size,'save buffer allocation too large')
        end
        local page=state.current
        local available=page:capacity()-state.index
        if count>available then
local extra=math.floor((count-available)/increment)+1
page=newBlock(page:capacity()+increment*extra,page)
state.current,state.index=page,0
        end
        local handle=newHandle(true)
        local r=blocks[handle]
        r.page,r.ranges,r.start,r.size=page,page.ranges,state.index,count
        r.owner=state.save
        blocks[handle]=r
        state.index,state.size=state.index+count,state.size+count
        return handle
    end
    function pool:resetBuffer()
        local state=assert(pools[self])
        local current=state.current
        local old=current.next
        current.next=nil
        while old do old=old:release() end
        current:reset()
        state.index,state.size=0,0
    end
    function block:onReleased()
        local r=blocks[self]
        if not r then return end
        blocks[self]=nil
        if r.lease then
r.ranges[r.lease]=nil
api.releaseManagedBuffer(r.lease)
        end
        if #free<512 then
for k in pairs(r) do r[k]=nil end
free[#free+1]=r
        end
    end
    local function record(self)
        local r=assert(blocks[self],'released buffer')
        assert(not r.page or activeBlock(self),'expired pooled buffer')
        return r
    end
    local function buffer(self)
        local r=record(self)
        assert(r.page and r.start+r.size<=r.page:capacity(),'invalid pooled range')
        if not r.data then
r.data,r.lease=api.managedBuffer(r.size)
r.ranges[r.lease]=r.start
        end
        return r.data
    end
    function block:isFree() return activeBlock(self)==nil end
    function block:release() block.onReleased(self) end
    function block:capacity() return record(self).size end
    function block:position()
        local data=record(self).data
        return data and data:position() or 0
    end
    function block:get(index)
        local r=record(self)
        assert(type(index)=='number' and index%1==0 and index>=0 and index<r.size,'invalid byte index')
        return r.data and r.data:get(index) or 0
    end
    function block:put(data,first,count)
        assert(type(data)=='table','expected a byte array')
        buffer(self):put(data,first,count)
    end
    function block:slice()
        local value=buffer(self)
        local bytes=value:array()
        assert(#bytes==value:capacity(),'invalid pooled byte array')
        return ByteBuffer.wrap(bytes)
    end
end

do
    local wrapped,allocated=weakKeys(),{}
    local methods={}
    local mt={__index=methods,__metatable=false}
    WrappedBuffer={}
    function WrappedBuffer.new(size)
        local b,lease=api.managedBuffer(checkedSize(size))
        local result=setmetatable({},mt)
        wrapped[result]={size=size,data=b,lease=lease}
        return result
    end
    function methods:capacity() return assert(wrapped[self]).size end
    function methods:getBuffer()
        local data=assert(wrapped[self].data,'disposed buffer')
        return data
    end
    function methods:isDisposed() return wrapped[self].data==nil end
    function methods:dispose()
        local r=assert(wrapped[self])
        assert(r.data,'buffer already disposed')
        api.releaseManagedBuffer(r.lease)
        r.data,r.lease=nil,nil
    end
    DirectBufferAllocator={}
    local allocator=DirectBufferAllocator
    function allocator.destroyDisposed()
        local n=0
        for i=1,#allocated do
local handle=allocated[i]
if not methods.isDisposed(handle) then
    n=n+1
    allocated[n]=handle
end
        end
        for i=#allocated,n+1,-1 do allocated[i]=nil end
    end
    function allocator.allocate(size)
        allocator.destroyDisposed()
        local handle=WrappedBuffer.new(size)
        allocated[#allocated+1]=handle
        return handle
    end
    function allocator.getBytesAllocated()
        allocator.destroyDisposed()
        local total=0
        for _,handle in ipairs(allocated) do total=total+methods.capacity(handle) end
        return total
    end
end
SaveBufferMap={}
SaveBufferMap.Buffer=api.worldRecord({'buffer','writer'},'Buffer','oo')
function SaveBufferMap.new()
    local result=setmetatable({},saveMT)
    local arena=ByteBufferPool.new()
    pools[arena].save={}
    saves[result]={pool=arena,entries=HashMap.new()}
    return result
end
function save:allocate(size) return assert(saves[self]).pool:allocate(size) end
-- Preflight a complete group before publishing any of its keys. No callbacks
-- run during allocation, so a rejected group cannot consume pool capacity.
function api.putSaveImages(target,images)
    local state=assert(saves[target],'invalid buffer map')
    local size=pools[state.pool].size
    local seen={}
    for _,row in ipairs(images) do
        local key,image=row[1],row[2]
        assert(type(key)=='string' and #key<=32767 and not seen[key],'invalid save key')
        seen[key]=true
        size=size+image:position()
        assert(size<=maxImage,'save buffer allocation too large')
    end
    for _,row in ipairs(images) do
        local b=row[2]
        local data=save.allocate(target,b:position())
        block.put(data,b:array(),0,b:position())
        save.put(target,row[1],data)
    end
end
local function isWriter(writer)
    return type(writer)=='function' or type(writer)=='table' and type(writer.accept)=='function'
end
function save:put(key,data,writer)
    local r=activeBlock(data)
    assert(type(key)=='string' and #key<=32767 and r and (writer==nil or isWriter(writer)),
        'invalid save entry')
    local state=assert(saves[self])
    local arena=pools[state.pool]
    assert(not r.owner or r.owner==arena.save,'foreign save buffer')
    if not r.owner then
        assert(r.size<=maxImage-arena.size,'save buffer allocation too large')
        r.owner=arena.save
        arena.size=arena.size+r.size
    end
    state.entries:put(key,SaveBufferMap.Buffer.new(data,writer))
end
function save:get(key)
    local value=assert(saves[self]).entries:get(key)
    if value and activeBlock(value:buffer()) then return value:buffer() end
end
function save:keySet() return assert(saves[self]).entries:keySet() end
function save:save(fallback)
    local entries=assert(saves[self]).entries
    local iter=entries:keySet():iterator()
    while iter:hasNext() do
        local key=iter:next()
        local entry=entries:get(key)
        local data,writer=entry:buffer(),entry:writer() or fallback
        assert(activeBlock(data) and isWriter(writer),'invalid save writer')
        if type(writer)=='function' then writer(key,data)
        else writer:accept(key,data) end
    end
end
function save:clear()
    local state=assert(saves[self])
    local values=state.entries:values():iterator()
    while values:hasNext() do block.onReleased(values:next():buffer()) end
    state.entries:clear()
    state.pool:resetBuffer()
end

-- A private save image survives MapItem.Reset in this VM. The logical key
-- never resolves to a file path. Other chunks in a supplied map are opaque.
local magic,worldVersion=0x574d5359,251
local savedMap
local function worldImage()
    local item=MapItem.worldMapInstance
    if not item then return end
    local fonts,indices,private=planSymbols(item.entries)
    local function length(text)
        assert(type(text)=='string' and #text<=32767,'invalid map string')
        return #text+2
    end
    local size=8+2+1+4
    for _,font in ipairs(fonts) do size=size+length(font) end
    for _,row in ipairs(private) do
        for i=1,8 do float(row[i]) end
        size=size+31+length(row[12])+(row[14] and 2 or 0)
+(row[7]~=0 and 4 or 0)+(row[8]~=24 and 4 or 0)
    end
    assert(size<=maxImage,'private map too large')
    local out=ByteBuffer.allocate(size)
    out:putInt(magic)
    out:putInt(worldVersion)
    writeSymbols(out,fonts,indices,private)
    assert(out:position()==size,'invalid map image size')
    return out:flip()
end
function MapItem.SaveWorldMap()
    local image=worldImage()
    if image then savedMap=image end
end
function MapItem.SaveWorldMapToBufferMap(target)
    local image=worldImage()
    if not image then return end
    local result=save.allocate(target,image:remaining())
    block.put(result,image:array(),0,image:remaining())
    save.put(target,'map_symbols.bin',result)
end
function MapItem.LoadWorldMap()
    local item=MapItem.getSingleton()
    if not item or not savedMap then return end
    local input=api.bufferCursor(savedMap)
    assert(input:getInt()==magic and input:getInt()==worldVersion,'invalid world map header')
    local rows=readSymbols(input,#item.entries)
    assert(not input:hasRemaining(),'trailing world map bytes')
    for _,row in ipairs(rows) do item.entries[#item.entries+1]=row end
    item.symbols=#item.entries
end
local function hasReadMap(self,item)
    return type(item)=='table' and item.getMediaId==mediaId
        and mediaId(item)~=nil and self:isPrintMediaRead(mediaId(item))
end
local history=api.readHistory
function api.readHistory(p,...)
    history(p,...)
    p.hasReadMap=hasReadMap
end
"#;

pub(super) fn install(lua: &Lua, api: &Table, defs: &inventory::Definitions) -> mlua::Result<()> {
    let ids = lua.create_table()?;
    for (registry, definition) in defs.scripts() {
        if let Some(id) = definition.script_map_id() {
            ids.raw_set(registry, id)?;
        }
    }
    let float = lua.create_function(|_, n: f32| {
        if n.is_finite() { Ok(n) } else { Err(bad()) }
    })?;
    let order = lua.create_function(|lua, mut fonts: Vec<String>| {
        if fonts.len() > 255 {
return Err(bad());
        }
        let mut capacity = 16u32;
        while fonts.len() * 4 > capacity as usize * 3 {
capacity *= 2;
        }
        fonts.sort_by_key(|value| {
let hash = value.encode_utf16().fold(0u32, |h, unit| {
    h.wrapping_mul(31).wrapping_add(u32::from(unit))
});
(hash ^ (hash >> 16)) & (capacity - 1)
        });
        lua.create_sequence_from(fonts)
    })?;
    lua.load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<()>((api.clone(), ids, float, order))
}
