use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(|_,n:f32|Ok(n))?))
}

// Script metadata only. Reading a style or sprite never creates a display.
const METHODS:&str=r#"
local api,float=...
local manager=getScriptManager()
local function trim(v) return (v or ''):match('^%s*(.-)%s*$') end
local function nonempty(v) if trim(v)~='' then return v end end
local function each(list,fn)
    for i=0,list:size()-1 do fn(list:get(i)) end
end
local function values(block,fn)
    each(block.values,function(field)
        local k,v=trim(field:getKey()),trim(field:getValue())
        if k~='' then fn(k,v) end
    end)
end
local function common(self,name,body)
    self:InitLoadPP(name)
    local block=assert(api.scriptParser.parse(body).children:get(0),'missing script body')
    self:LoadCommonBlock(block)
    return block
end
local function register(name,one,many,ctor)
    local kind=assert(ScriptType[name])
    api.registerScriptType(kind,ctor)
    manager[one]=function(self,key) return api.findScript(kind,key) end
    manager[many]=function() return api.scriptBucketCollection(kind):getAllScripts() end
end
local function getters(class,keys)
    for token in keys:gmatch('%S+') do
        local key=token:sub(1,1):lower()..token:sub(2)
        class['get'..token]=function(self) return self[key] end
    end
end
local function bind(kind,class,record)
    return api.baseScriptObject(kind,setmetatable(record,{__index=class}))
end
local debug={}
ScriptManager.Base,ScriptManager.Base_Module,ScriptManager.VanillaID='Base','Base.','pz-vanilla'
function ScriptManager.EnableDebug(kind,enabled) debug[kind]=enabled==true or nil end
function ScriptManager.isDebugEnabled(kind) return debug[kind]==true end
function ScriptManager.println(value,message)
    local kind=value.getScriptObjectType and value:getScriptObjectType() or value
    if debug[kind] then DebugLog.Script:println('['..tostring(kind)..'] '..message) end
end

local sprite={}
SpriteModel={}
function SpriteModel.new(kind)
    return bind(kind or ScriptType.SpriteModel,sprite,
        {translate=Vector3f.new(),rotate=Vector3f.new(),scale=1,animationTime=-1})
end
getters(sprite,'ModelScriptName TextureName Translate Rotate Scale AnimationName AnimationTime RuntimeString')
function sprite:setModelScriptName(v) self.modelScriptName=v end
function sprite:setTextureName(v) self.textureName=nonempty(v) end
function sprite:setAnimationName(v) self.animationName=v end
function sprite:setAnimationTime(v) self.animationTime=float(v) end
function sprite:setRuntimeString(v) self.runtimeString=nonempty(v) end
function sprite:setScale(scale) self.scale=float(scale) end
function sprite:set(other)
    self.modelScriptName,self.textureName=other.modelScriptName,other.textureName
    self.translate:set(other.translate)
    self.rotate:set(other.rotate)
    self.scale,self.animationName,self.animationTime=other.scale,other.animationName,other.animationTime
    return self
end
function sprite:parseVector3f(text,out)
    local a,b,c=text:match('^([^ ]*) ([^ ]*) ([^ ]*)')
    assert(c,'expected three coordinates')
    out:set(tonumber(a) or 0,tonumber(b) or 0,tonumber(c) or 0)
end
function sprite:Load(name,body)
    local block=common(self,name,body)
    local function read(key)
        local v=block:getValue(key)
        if v then return trim(v:getValue()) end
    end
    self.modelScriptName=assert(read('modelScript'))
    local texture=read('texture')
    if texture then self:setTextureName(texture) end
    self:parseVector3f(assert(read('translate')),self.translate)
    self:parseVector3f(assert(read('rotate')),self.rotate)
    local scale=read('scale')
    assert(scale,'missing sprite scale')
    self:setScale(tonumber(scale) or 1)
    local animation=read('animation')
    if animation then self.animationName=nonempty(animation) end
    local at=read('animationTime')
    if at then self:setAnimationTime(tonumber(at) or -1) end
    api.registerScript(self)
end
function manager:addSpriteModel(s) api.registerScript(s) end
register('SpriteModel','getSpriteModel','getAllSpriteModels',function() return SpriteModel.new() end)

local colors={}
XuiColorsScript={}
function XuiColorsScript.new() return bind(ScriptType.XuiColor,colors,{colorMap=HashMap.new()}) end
getters(colors,'Name ColorMap')
function colors:LoadColorsBlock(block)
    values(block,function(key,value)
        if value=='' then return end
        local color=Color.new()
        local words={}
        for token in (value..':'):gmatch('([^:]*):') do words[#words+1]=trim(token) end
        while #words>0 and words[#words]=='' do table.remove(words) end
        local rgb=#words>1 and words[1]:lower()=='rgb'
        local offset=rgb and 1 or 0
        for i,channel in ipairs({'r','g','b','a'}) do
            local v=words[i+offset]
            if v then
                local n=tonumber(v)
                assert(n,'invalid color component')
                color[channel]=float(float(n)/(rgb and 255 or 1))
            end
        end
        self.colorMap:put(key,color)
    end)
end
function colors:Load(name,body)
    self.name=name
    self:LoadColorsBlock(common(self,name,body))
    api.registerScript(self)
end
register('XuiColor','getXuiColor','getAllXuiColors',XuiColorsScript.new)

local config={}
local types=api.enumClass('zombie.scripting.ui.XuiVarType')
local allowed={'String','StringList','TranslateString','Double','Boolean','FontType','Color','Texture'}
XuiConfigScript={}
function XuiConfigScript.new()
    local data=HashMap.new()
    for _,key in ipairs(allowed) do data:put(assert(types[key]),ArrayList.new()) end
    return bind(ScriptType.XuiConfig,config,{varConfigs=data})
end
getters(config,'VarConfigs')
function config:reset()
    for _,key in ipairs(allowed) do self.varConfigs:get(types[key]):clear() end
end
function config:otherTypesContainsKey(key,ignore)
    for _,token in ipairs(allowed) do
        local kind=types[token]
        if kind~=ignore and self.varConfigs:get(kind):contains(key) then return true end
    end
    return false
end
function config:LoadVarTypeBlock(kind,block)
    local list=assert(self.varConfigs:get(kind),'unsupported variable type')
    each(block.values,function(value)
        local key=trim(value.string)
        if key=='' then return end
        assert(not self:otherTypesContainsKey(key,kind),'duplicate variable type for '..key)
        if not list:contains(key) then list:add(key) end
    end)
end
function config:Load(name,body)
    local block=common(self,name,body)
    each(block.children,function(child) self:LoadVarTypeBlock(assert(types[child.type]),child) end)
    api.registerScript(self)
end
register('XuiConfig','getXuiConfigScript','getAllXuiConfigScripts',XuiConfigScript.new)

local skin,entity,component,style={},{},{},{}
XuiSkinScript={}
local function newEntity()
    return setmetatable({componentUiScriptMap=HashMap.new(),clearComponents=false},{__index=entity})
end
local function newStyle()
    return setmetatable({defaultStyleBlock=HashMap.new(),styleBlocks=HashMap.new()},{__index=style})
end
local function newComponent()
    return setmetatable({listOrderZset=false,listOrderZ=0,enabled=true,enabledSet=false},{__index=component})
end
function XuiSkinScript.new()
    return bind(ScriptType.XuiSkin,skin,{imports=ArrayList.new(),defaultEntityUiScript=newEntity(),
        entityUiScriptMap=HashMap.new(),styleInfoMap=HashMap.new(),colorsScript=XuiColorsScript.new()})
end
getters(skin,'Imports DefaultEntityUiScript EntityUiScriptMap StyleInfoMap ColorsScript')
getters(entity,'LuaWindowClass XuiStyle LuaCanOpenWindow LuaOpenWindow DisplayName Description BuildDescription IconPath ComponentUiScriptMap')
getters(component,'LuaPanelClass XuiStyle DisplayName IconPath ListOrderZ')
getters(style,'DefaultStyleBlock StyleBlocks')
function component:isListOrderZ() return self.listOrderZset end
function component:isEnabledSet() return self.enabledSet end
function component:isEnabled() return self.enabled end
function entity:isClearComponents() return self.clearComponents end
function entity:reset()
    self.luaWindowClass,self.xuiStyle,self.luaCanOpenWindow,self.luaOpenWindow=nil,nil,nil,nil
    self.displayName,self.description,self.buildDescription,self.iconPath=nil,nil,nil,nil
    self.clearComponents=false
    self.componentUiScriptMap:clear()
end
function skin:reset()
    self.imports:clear()
    self.defaultEntityUiScript:reset()
    self.entityUiScriptMap:clear()
    self.styleInfoMap:clear()
    self.colorsScript:getColorMap():clear()
end
local function ensure(map,key,ctor)
    local value=map:get(key)
    if not value then value=ctor() map:put(key,value) end
    return value
end
function skin:LoadStyleBlock(block)
    local info=ensure(self.styleInfoMap,block.type,newStyle)
    local map=info.defaultStyleBlock
    if nonempty(block.id) then
        assert(block.id:lower()~='default' and not block.id:find('.',1,true),'invalid style name')
        map=ensure(info.styleBlocks,block.id,HashMap.new)
    end
    values(block,function(key,value)
        local v=value:match('^"(.*)"$') or value
        if v=='' or v:lower()=='nil' or v:lower()=='null' then v=nil end
        map:put(key,v)
    end)
end
function skin:LoadImports(block)
    each(block.values,function(value)
        local name=trim(value.string)
        if name~='' then self.imports:add(name) end
    end)
end
local function panel(e,name)
    local kind=assert(ComponentType[name],'unknown component '..name)
    return ensure(e.componentUiScriptMap,kind,newComponent)
end
local panelKeys={luapanelclass='luaPanelClass',xuistyle='xuiStyle',displayname='displayName',icon='iconPath'}
function skin:LoadComponentBlock(block,e)
    local info=panel(e,block.type)
    values(block,function(k,v)
        if v=='' then return end
        local key=k:lower()
        if panelKeys[key] then info[panelKeys[key]]=v
        elseif key=='listorderz' then
            local n=tonumber(v)
            assert(n and v:match('^[+-]?%d+$') and n>=-2147483648 and n<=2147483647,'invalid component order')
            info.listOrderZ,info.listOrderZset=n,true
        elseif key=='enabled' then info.enabled,info.enabledSet=v:lower()=='true',true end
    end)
end
function skin:LoadComponents(block,e)
    values(block,function(k,v)
        if v=='' then return end
        local info=panel(e,k)
        if v:find(':',1,true) then
            local class,style=v:match('^([^:]*):([^:]+)')
            assert(style,'missing component style')
            info.luaPanelClass,info.xuiStyle=class,style
        else info.luaPanelClass=v end
    end)
    each(block.children,function(child) self:LoadComponentBlock(child,e) end)
end
local entityKeys={luawindowclass='luaWindowClass',xuistyle='xuiStyle',luacanopenwindow='luaCanOpenWindow',
    luaopenwindow='luaOpenWindow',description='description',builddescription='buildDescription',icon='iconPath'}
function skin:LoadEntityBlock(block)
    local e=self.defaultEntityUiScript
    if nonempty(block.id) then
        assert(block.id:lower()~='default','reserved entity name')
        e=ensure(self.entityUiScriptMap,block.id,newEntity)
    end
    values(block,function(k,v)
        if v=='' then return end
        local key=k:lower()
        if entityKeys[key] then e[entityKeys[key]]=v
        elseif key=='clearcomponents' then e.clearComponents=v:lower()=='true'
        elseif key=='displayname' then
            local token=v:gsub(' ','')
            local text=Translator.getRecipeName(token)
            e.displayName=text and text:lower()~=token:lower() and text or v
        end
    end)
    each(block.children,function(child)
        if child.type:lower()=='components' then self:LoadComponents(child,e) end
    end)
end
function skin:Load(name,body)
    local block=common(self,name,body)
    each(block.children,function(child)
        local t=child.type:lower()
        if t=='imports' then self:LoadImports(child)
        elseif t=='entity' then self:LoadEntityBlock(child)
        elseif t=='colors' then self.colorsScript:LoadColorsBlock(child)
        else self:LoadStyleBlock(child) end
    end)
    api.registerScript(self)
end
register('XuiSkin','getXuiSkinScript','getAllXuiSkinScripts',XuiSkinScript.new)
"#;
