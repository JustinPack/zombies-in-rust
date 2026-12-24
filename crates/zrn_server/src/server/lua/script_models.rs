//! Definition metadata for script lookups. These records do not require a
//! renderer, filesystem access, texture loading or model instantiation.
use super::{Lua, Table, ChunkMode};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float = lua.create_function(|_, value: f32| Ok(value))?;
    let boolean = lua.create_function(|_, value: String| {
        Ok(crate::server::strings::boolean(&value).unwrap_or(false))
    })?;
    let int = lua.create_function(|_, s: String| Ok(crate::server::strings::integer(&s)))?;
    lua.load(MODELS).set_mode(ChunkMode::Text).call::<()>((api, float, boolean, int))
}

const MODELS: &str = r#"
local api,float,boolean,parseInt=...
local manager=getScriptManager()
local base=manager:getModule('Base',false)
local function trim(text) return (text:match('^%s*(.-)%s*$')) end
local function nonempty(text)
    if text and text:find('%S') then return text end
end
local function valueAt(block,i)
    local entry=block.values:get(i)
    return trim(entry:getKey()),trim(entry:getValue())
end
local function loadBlock(self,name,text)
    if not api.currentScriptObject then api.prepareDefinition(self,name) end
    local root=api.scriptParser.parse(text,self:getScriptObjectFullType()).children:get(0)
    self:LoadCommonBlock(root)
    return root
end

local dressed={}
local mannequinMT={__index=dressed}
local fields={model='ModelScriptName',texture='Texture',animset='AnimSet',animstate='AnimState',
              pose='Pose',outfit='Outfit'}
MannequinScript={}
function MannequinScript.new()
    return api.baseScriptObject(ScriptType.Mannequin,setmetatable({female=true},mannequinMT))
end
function dressed:getName() return self.name end
function dressed:isFemale() return self.female end
function dressed:setFemale(value) self.female=value end
for key,name in pairs(fields) do
    dressed['get'..name]=function(self) return self[key] end
    dressed['set'..name]=function(self,text) self[key]=nonempty(text) end
end
function dressed:Load(name,text)
    local block=loadBlock(self,name,text)
    self.name=self:getScriptObjectName()
    for i=0,block.values:size()-1 do
        local key,value=valueAt(block,i)
        key=key:lower()
        if key=='female' then self.female=boolean(value)
        elseif fields[key] then self[key]=nonempty(value) end
    end
    api.registerScript(self)
end
function dressed:reset()
    for key in pairs(fields) do self[key]=nil end
end
api.registerScriptType(ScriptType.Mannequin,MannequinScript.new)
function manager:getMannequinScript(name) return api.findScript(ScriptType.Mannequin,name) end
function manager:getAllMannequinScripts() return api.listScripts(ScriptType.Mannequin) end
function base:getMannequinScript(name) return manager:getMannequinScript(name) end

local vec={}
local vectorMT={__index=vec}
Vector3f={}
function vec:set(x,y,z)
    if type(x)=='table' then x,y,z=x.x,x.y,x.z
    elseif y==nil and z==nil then x=x or 0 y,z=x,x end
    self.x,self.y,self.z=float(x),float(y),float(z)
    return self
end
function Vector3f.new(...) return setmetatable({},vectorMT):set(...) end
function vec:mul(scale) return self:set(self.x*scale,self.y*scale,self.z*scale) end
function vec:lengthSquared() return float(float(float(self.x*self.x)+float(self.y*self.y))+float(self.z*self.z)) end
function vec:length() return float(math.sqrt(self:lengthSquared())) end
function vec:zero() return self:set(0) end

local point={}
local pointMT={__index=point}
ModelAttachment={}
function ModelAttachment.new(id)
    local value=setmetatable({offset=Vector3f.new(),rotate=Vector3f.new(),scale=1,
                              zoffset=0,updateConstraint=true},pointMT)
    value:setId(id)
    return value
end
function point:setOwner(owner) self.owner=owner end
function point:getId() return self.id end
function point:setId(id)
    assert(nonempty(id),'missing attachment identifier')
    if self.owner and self.owner.beforeRenameAttachment then self.owner:beforeRenameAttachment(self) end
    self.id=id
    if self.owner and self.owner.afterRenameAttachment then self.owner:afterRenameAttachment(self) end
end
function point:getOffset() return self.offset end
function point:getRotate() return self.rotate end
function point:getScale() return self.scale end
function point:setScale(value) self.scale=float(math.max(value,0.01)) end
function point:getBone() return self.bone end
function point:setBone(name) self.bone=nonempty(trim(name)) end
function point:getCanAttach() return self.canAttach end
function point:setCanAttach(list) self.canAttach=list end
function point:getZOffset() return self.zoffset end
function point:setZOffset(value) self.zoffset=float(value) end
function point:isUpdateConstraint() return self.updateConstraint end
function point:setUpdateConstraint(enabled) self.updateConstraint=enabled end

local model={}
local modelMT={__index=model}
ModelScript={DEFAULT_SHADER_NAME='basicEffect'}
function ModelScript.new()
    local m=api.baseScriptObject(ScriptType.Model,setmetatable({
        attachments=ArrayList.new(),attachmentById=HashMap.new(),boneWeights=ArrayList.new(),
        scale=1,static=true,invertX=false,cullFace=-1
    },modelMT))
    local init=m.InitLoadPP
    function m:InitLoadPP(name)
        init(self,name)
        self.fileName,self.name=manager.currentFileName,name
    end
    return m
end
function model:getName() return self.name end
function model:getFullType() return self:getModule():getName()..'.'..self.name end
function model:getMeshName() return self.meshName end
function model:getTextureName(allowNull)
    if not allowNull and not nonempty(self.textureName) then return self.meshName end
    return self.textureName
end
function model:getShaderName() return nonempty(self.shaderName) or 'basicEffect' end
function model:getModelManagerKey() return self.modelManagerKey end
function model:setModelManagerKey(value) self.modelManagerKey=value end
function model:getFileName() return self.fileName end
function model:getAttachmentCount() return self.attachments:size() end
function model:getAttachment(index) return self.attachments:get(index) end
function model:getAttachmentById(id)
    if type(id)=='table' then id=id:getId() end
    if id then return self.attachmentById:get(id) end
end
function model:beforeRenameAttachment(attachment) self.attachmentById:remove(attachment:getId()) end
function model:afterRenameAttachment(attachment) self.attachmentById:put(attachment:getId(),attachment) end
function model:addAttachmentAt(index,attachment)
    self.attachments:add(index,attachment)
    attachment:setOwner(self)
    self:afterRenameAttachment(attachment)
    return attachment
end
function model:addAttachment(attachment) return self:addAttachmentAt(self.attachments:size(),attachment) end
function model:removeAttachment(value)
    local entry=value
    if type(value)=='number' then entry=self:getAttachment(value) end
    self.attachments:remove(value)
    self:beforeRenameAttachment(entry)
    entry:setOwner(nil)
    return entry
end
function model:scaleAttachmentOffset(scale)
    for i=0,self:getAttachmentCount()-1 do self:getAttachment(i):getOffset():mul(float(scale)) end
end
function model:isStatic() return self.static end
function model:reset()
    self.name,self.meshName,self.textureName,self.shaderName,self.modelManagerKey=nil,nil,nil,nil,nil
    self.invertX,self.static,self.scale,self.cullFace=false,true,1,-1
    self.boneWeights:clear()
end
local function attachment(self,child)
    local p=self:getAttachmentById(child.id) or self:addAttachment(ModelAttachment.new(child.id))
    for k=0,child.values:size()-1 do
        local field,value=valueAt(child,k)
        if field=='bone' then p:setBone(value)
        elseif field=='offset' then self:LoadVector3(value,p:getOffset())
        elseif field=='rotate' then self:LoadVector3(value,p:getRotate())
        elseif field=='scale' then p:setScale(tonumber(value) or 1) end
    end
end
local function weight(name,value)
    return {boneName=name,weight=float(value or 1),includeDescendants=true}
end
local faces={front=1028,back=1029,none=0}
function model:Load(name,text)
    local block=loadBlock(self,name,text)
    for i=0,block.children:size()-1 do
        local child=block.children:get(i)
        if child.type=='attachment' then attachment(self,child) end
    end
    local rescale=false
    for i=0,block.values:size()-1 do
        local key,value=valueAt(block,i)
        key=key:lower()
        if key=='mesh' then self.meshName=value
        elseif key=='scale' then self.scale=float(assert(tonumber(value),'invalid model scale'))
        elseif key=='shader' then self.shaderName=value
        elseif key=='static' then self.static=value:lower()=='true'
        elseif key=='texture' then self.textureName=value
        elseif key=='invertx' then self.invertX=value:lower()=='true'
        elseif key=='cullface' then self.cullFace=faces[value:lower()] or self.cullFace
        elseif key=='postprocess' then self.postProcess=value
        elseif key=='undocorescale' then rescale=value:lower()=='true'
        elseif key=='animationsmesh' then self.animationsMesh=nonempty(value)
        elseif key=='boneweight' then
            local name,n=value:match('^(%S+)%s+(%S+)$')
            if name then
                local entry=weight(name,tonumber(n))
                entry.includeDescendants=false
                self.boneWeights:add(entry)
            end
        end
    end
    if rescale then self.scale=float(self.scale*float(2/3)) end
    api.registerScript(self)
end
api.registerScriptType(ScriptType.Model,ModelScript.new)
function manager:getModelScript(name) return api.findScript(ScriptType.Model,name) end
function manager:getAllModelScripts() return api.listScripts(ScriptType.Model) end
function manager:addModelScript(value) api.registerScript(value) end
function base:getModelScript(name) return manager:getModelScript(name) end
function manager:resolveModelScript(module,name)
    if not nonempty(name) then return end
    if name:find('.',1,true) then return name end
    local found=module and module.getModelScript and module:getModelScript(name)
    if found then return found:getFullType() end
    local scripts=self:getAllModelScripts()
    for i=0,scripts:size()-1 do
        local entry=scripts:get(i)
        if entry:getModule()~=module and not entry:getModule().disabled and entry:getName()==name then
            return entry:getFullType()
        end
    end
    return '???.'..name
end
local function bind(kind,class,single,plural,new)
    api.registerScriptType(kind,new or class.new)
    manager[single]=function(self,name) return api.findScript(kind,name) end
    manager[plural]=function(self) return api.listScripts(kind) end
    base[single]=function(self,name) return manager[single](manager,name) end
end
local function fieldsOf(block)
    local i=-1
    return function()
        i=i+1
        if i<block.values:size() then return valueAt(block,i) end
    end
end
AnimationsMesh={}
function AnimationsMesh.new()
    local m=api.baseScriptObject(ScriptType.AnimationMesh)
    m.animationDirectories,m.animationPrefixes=ArrayList.new(),ArrayList.new()
    m.keepMeshAnimations=false
    function m:Load(name,text)
        for key,value in fieldsOf(loadBlock(self,name,text)) do
            local k=key:lower()
            if k=='meshfile' then self.meshFile=value
            elseif k=='animationdirectory' then self.animationDirectories:add(value)
            elseif k=='animationprefix' then self.animationPrefixes:add(value)
            elseif k=='keepmeshanimations' then self.keepMeshAnimations=boolean(value)
            elseif k=='postprocess' then self.postProcess=value end
        end
        api.registerScript(self)
    end
    function m:reset()
        self.meshFile,self.modelMesh=nil,nil
        self.animationDirectories:clear()
        self.animationPrefixes:clear()
    end
    return m
end
bind(ScriptType.AnimationMesh,AnimationsMesh,'getAnimationsMesh','getAllAnimationsMeshes')

PhysicsShapeScript={}
local function vector(value,dest)
    local a,b,c=value:match('^([^ ]*) ([^ ]*) ([^ ]*)')
    assert(c,'incomplete shape vector')
    dest:set(tonumber(a) or 0,tonumber(b) or 0,tonumber(c) or 0)
end
function PhysicsShapeScript.new()
    local s=api.baseScriptObject(ScriptType.PhysicsShape)
    s.translate,s.rotate,s.scale,s.allMeshes=Vector3f.new(),Vector3f.new(),1,false
    function s:Load(name,text)
        local rescale=false
        for key,value in fieldsOf(loadBlock(self,name,text)) do
            local k=key:lower()
            if k=='mesh' then self.meshName=value
            elseif k=='translate' then vector(value,self.translate)
            elseif k=='rotate' then vector(value,self.rotate)
            elseif k=='scale' then self.scale=float(assert(tonumber(value),'invalid shape scale'))
            elseif k=='allmeshes' then self.allMeshes=value:lower()=='true'
            elseif k=='postprocess' then self.postProcess=value
            elseif k=='undocorescale' then rescale=value:lower()=='true' end
        end
        if rescale then self.scale=float(self.scale*float(2/3)) end
        api.registerScript(self)
    end
    return s
end
bind(ScriptType.PhysicsShape,PhysicsShapeScript,'getPhysicsShape','getAllPhysicsShapes')

SoundTimelineScript={}
function SoundTimelineScript.new()
    local s=api.baseScriptObject(ScriptType.SoundTimeline)
    local positions={}
    function s:Load(name,text)
        local block=loadBlock(self,name,text)
        self.eventName=self:getScriptObjectName()
        for key,value in fieldsOf(block) do positions[key]=parseInt(value) or 0 end
        api.registerScript(self)
    end
    function s:getEventName() return self.eventName end
    function s:getPosition(id) return positions[id] or -1 end
    function s:reset() positions={} end
    return s
end
bind(ScriptType.SoundTimeline,SoundTimelineScript,'getSoundTimeline','getAllSoundTimelines')

VehicleEngineRPM={MAX_GEARS=8}
local function gear(change,after)
    local data={gearChange=float(change or 0),afterGearChange=float(after or 0)}
    function data:reset() self.gearChange,self.afterGearChange=0,0 end
    return data
end
local function loadGear(block)
    local data=gear()
    for k,v in fieldsOf(block) do
        assert(k=='gearChange' or k=='afterGearChange','unknown engine RPM field')
        data[k]=float(tonumber(v) or 0)
    end
    for i=0,block.children:size()-1 do
        assert(block.children:get(i).type=='xxx','unknown engine RPM child')
    end
    return data
end
function VehicleEngineRPM.new()
    local r=api.baseScriptObject(ScriptType.VehicleEngineRPM)
    r.rpmData={n=8}
    function r:getName() return self.name end
    function r:Load(name,text)
        local block=loadBlock(self,name,text)
        local version
        for k,v in fieldsOf(block) do
            if k=='VERSION' then
                version=parseInt(v)
                assert(version==0 or version==1,'unknown engine RPM version')
            end
        end
        assert(version~=nil,'missing engine RPM version')
        local count=block.children:size()
        assert(count<=8,'too many engine RPM gears')
        local values={}
        for i=1,count do
            local child=block.children:get(i-1)
            assert(child.type=='data','expected engine RPM data')
            values[i]=loadGear(child)
        end
        self.name=self:getScriptObjectName()
        for i=1,count do self.rpmData[i]=values[i] end
        api.registerScript(self)
    end
    function r:reset()
        for i=1,8 do
            local data=self.rpmData[i]
            if data then data:reset() end
        end
    end
    return r
end
bind(ScriptType.VehicleEngineRPM,VehicleEngineRPM,'getVehicleEngineRPM','getAllVehicleEngineRPMs')

GameEntityTemplate={}
function GameEntityTemplate.new(module,name,body)
    local key=api.baseScriptObject(ScriptType.EntityTemplate)
    key:setModule(module)
    key:InitLoadPP(name)
    key.name,key.body=name,body
    function key:getScript()
        if self.script then return self.script end
        assert(not self.expanding,'recursive entity template')
        self.expanding=true
        local value=GameEntityScript.new()
        value:setModule(self:getModule())
        value:InitLoadPP(self.name)
        value:Load(self.name,self.body)
        self.expanding=nil
        self.script=value
        return value
    end
    return key
end
bind(ScriptType.EntityTemplate,GameEntityTemplate,'getGameEntityTemplate','getAllGameEntityTemplates',
    function(module,name,tag,body) return GameEntityTemplate.new(module,name,body) end)
"#;
