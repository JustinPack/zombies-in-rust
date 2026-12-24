use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(|_,n:f32|Ok(n))?))
}

// Only the script-side data is shared within this VM. No physics backend
// or script-controlled filesystem path is available to the dedicated host.
const METHODS:&str=r#"
local api,float=...
local kind,manager=ScriptType.Ragdoll,getScriptManager()
local methods,sections={},{}
RagdollScript={NumberOfRagdollBodyDynamics=8}
local function fieldValue(t,v)
    if t=='boolean' then return v~=nil and v:lower()=='true' end
    if t=='vector' then return Vector3.new() end
    if v==nil then return 0 end
    if t=='float' then return float(assert(tonumber(v),'invalid rig parameter')) end
    local n=tonumber(v)
    assert(v:match('^[+-]?%d+$') and n and n>=-2147483648 and n<=2147483647,'invalid rig index')
    return n
end
local function section(name,plural,fields,defaults)
    local rows=ArrayList.new()
    local spec={token='_'..name:lower(),file='_'..plural:lower(),loader='load'..plural}
    sections[#sections+1]=spec
    local function new()
        local obj={}
        for key,t in pairs(fields) do
            obj[key]=fieldValue(t)
            if defaults[key] then obj[defaults[key]]=fieldValue(t) end
        end
        return obj
    end
    methods[spec.loader]=function(self,block)
        local row=new()
        for i=0,block.values:size()-1 do
            local pair=block.values:get(i)
            local key=pair:getKey():match('^%s*(.-)%s*$')
            local t,copy=fields[key],defaults[key]
            if t then
                local v=pair:getValue():match('^%s*(.-)%s*$')
                if t=='vector' then
                    self:LoadVector3(v,row[key])
                    if copy then row[copy]:set(row[key]) end
                else
                    row[key]=fieldValue(t,v)
                    if copy then row[copy]=row[key] end
                end
            end
        end
        rows:add(row)
    end
    RagdollScript['getRagdoll'..name..'List']=function() return rows end
    RagdollScript['reset'..plural..'ToDefaultValues']=function()
        for i=0,rows:size()-1 do
            local row=rows:get(i)
            for key,copy in pairs(defaults) do
                if fields[key]=='vector' then row[key]:set(row[copy])
                elseif key~='original' then row[key]=row[copy] end
            end
        end
    end
    return {new=new}
end
local function copies(names)
    local map={}
    for name in names:gmatch('%S+') do map[name]='default'..name:sub(1,1):upper()..name:sub(2) end
    return map
end
RagdollConstraint=section('Constraint','Constraints',{
    joint='int',constraintType='int',constraintPartA='int',constraintPartB='int',
    constraintAxisA='vector',constraintAxisB='vector',constraintPositionOffsetA='vector',
    constraintPositionOffsetB='vector',constraintLimit='vector',constraintLimitExtended='vector'
},copies('constraintAxisA constraintAxisB constraintPositionOffsetA constraintPositionOffsetB constraintLimit constraintLimitExtended'))
RagdollAnchor=section('Anchor','Anchors',{
    bone='int',bodyPart='int',enabled='boolean',reverse='boolean',original='boolean'
},copies('bodyPart enabled reverse original'))
RagdollBodyPartInfo=section('BodyPartInfo','BodyPartInfo',{
    part='int',calculateLength='boolean',radius='float',height='float',gap='float',
    shape='int',mass='float',offset='vector'
},copies('calculateLength radius height gap shape mass offset'))
RagdollBodyDynamics=section('BodyDynamics','BodyDynamics',{
    part='int',linearDamping='float',angularDamping='float',deactivationTime='float',
    linearSleepingThreshold='float',angularSleepingThreshold='float',friction='float',rollingFriction='float'
},copies('linearDamping angularDamping deactivationTime linearSleepingThreshold angularSleepingThreshold friction rollingFriction'))
function RagdollScript.new()
    local result=api.baseScriptObject(kind,setmetatable({},{__index=methods}))
    local initialize=result.InitLoadPP
    function result:InitLoadPP(name)
        initialize(self,name)
        local file=manager.currentFileName or ''
        for _,spec in ipairs(sections) do
            if file:find(spec.file,1,true) then spec.origin=file break end
        end
    end
    return result
end
function methods:Load(name,text)
    self:InitLoadPP(name)
    local block=api.scriptParser.parse(text).children:get(0)
    self:LoadCommonBlock(block)
    for _,spec in ipairs(sections) do
        if block.id:find(spec.token,1,true) then self[spec.loader](self,block) break end
    end
    api.registerScript(self)
end
api.registerScriptType(kind,RagdollScript.new)
function manager:getRagdollScript(name) return api.findScript(kind,name) end
"#;
