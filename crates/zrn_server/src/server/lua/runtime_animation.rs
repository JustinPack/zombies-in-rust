use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(|_,n:f32|Ok(n))?))
}

// All input clips are provided by the operator VM. A new clip becomes
// visible to animation tracks only after all its frame commands finish.
const METHODS:&str=r#"
local api,f=...
local clips=HashMap.new()
local models={}
ModelManager={instance=models}
api.installActorModels(models)
api.attachAnimationAssets(models,clips)
function models:addAnimationClip(name,clip)
    assert(type(name)=='string' and clip and clip.getBoneFramesAt,'expected named animation clip')
    clips:put(name,clip)
end
function models:getAnimationClip(name) return clips:get(name) end
function models:getAllAnimationClips() return clips:values() end
local function pair(frames,t,duration)
    local i=1
    while i<#frames and t>=frames[i+1].time do i=i+1 end
    local a,b=frames[i],frames[i%#frames+1]
    local delta=f(b.time-a.time)
    return a,b,delta<0 and f(delta+duration) or delta
end
local util={}
KeyframeUtil=util
function util.GetKeyFramePosition(frames,t,duration)
    local v=Vector3f.new()
    if #frames==0 then return v end
    t=f(t)
    local a,b,d=pair(frames,t,duration)
    if d<=0 then return v:set(a.position) end
    -- The position calculation divides by the raw interval even when
    -- the clip wraps. The rotation calculation uses the wrapped interval.
    local u=f(f(t-a.time)/f(b.time-a.time))
    for _,key in ipairs({'x','y','z'}) do
        local start=a.position[key]
        v[key]=f(start+f(u*f(b.position[key]-start)))
    end
    return v
end
local axis={'x','y','z','w'}
function util.GetKeyFrameRotation(frames,t,duration)
    local q=HelperFunctions.allocQuaternion(0,0,0,1)
    if #frames==0 then return q end
    t=f(t)
    local a,b,d=pair(frames,t,duration)
    if d<=0 then q:set(a.rotation) return q end
    local u=f(f(t-a.time)/d)
    local dot=0
    for _,k in ipairs(axis) do dot=f(dot+f(a.rotation[k]*b.rotation[k])) end
    local left,right=1-u,u
    if 1-math.abs(dot)>0.0001 then
        local theta=math.acos(math.abs(dot))
        local denom=math.sin(theta)
        left,right=math.sin(left*theta)/denom,math.sin(right*theta)/denom
    end
    if dot<0 then right=-right end
    for _,k in ipairs(axis) do q[k]=f(left*a.rotation[k]+right*b.rotation[k]) end
    return q
end
local command={}
local function copy(multiple)
    return setmetatable({frame=0,first=0,last=0,multiple=multiple,fps=30,sourceFps=30},{__index=command})
end
CopyFrame={new=function() return copy(false) end}
CopyFrames={new=function() return copy(true) end}
local function parseFrame(s)
    local i=tonumber(s)
    if s:match('^[+-]?%d+$') and i and i>=-2147483648 and i<=2147483647 then return i end
    return 1
end
function command:parse(block)
    for i=0,block.values:size()-1 do
        local row=block.values:get(i)
        local key=row:getKey():match('^%s*(.-)%s*$'):lower()
        local v=row:getValue():match('^%s*(.-)%s*$')
        if key=='source' then self.source=v
        elseif key=='frame' then self.frame=parseFrame(v)
        elseif not self.multiple and key=='sourceframe' then self.first=parseFrame(v) self.last=self.first
        elseif self.multiple and key=='sourceframe1' then self.first=parseFrame(v)
        elseif self.multiple and key=='sourceframe2' then self.last=parseFrame(v) end
    end
end
function command:exec(out)
    local clip=assert(models:getAnimationClip(self.source),'unknown source animation')
    local duration=clip:getDuration()
    for bone=0,59 do
        local frames=clip:getBoneFramesAt(bone)
        local first=frames[1]
        if first then
            for index=self.first,self.last do
                local t=f(f(index-1)/self.sourceFps)
                local frame=Keyframe.new()
                frame.time=f(f(self.frame-1+index-self.first)/self.fps)
                frame.bone,frame.boneName,frame.scale=first.bone,first.boneName,first.scale
                frame.position=util.GetKeyFramePosition(frames,t,duration)
                frame.rotation=util.GetKeyFrameRotation(frames,t,duration)
                out:add(frame)
            end
        end
    end
end
local kind=ScriptType.RuntimeAnimation
local runtime={}
RuntimeAnimationScript={}
function RuntimeAnimationScript.new()
    local result=api.baseScriptObject(kind,setmetatable({commands=ArrayList.new()},{__index=runtime}))
    result.name=tostring(result)
    return result
end
function runtime:Load(name,text)
    self.name=name
    self:InitLoadPP(name)
    local block=api.scriptParser.parse(text).children:get(0)
    self:LoadCommonBlock(block)
    for i=0,block.children:size()-1 do
        local child=block.children:get(i)
        if child.type=='CopyFrame' or child.type=='CopyFrames' then
            local op=copy(child.type=='CopyFrames')
            op:parse(child)
            self.commands:add(op)
        end
    end
    api.registerScript(self)
end
function runtime:exec()
    local keys=ArrayList.new()
    for i=0,self.commands:size()-1 do self.commands:get(i):exec(keys) end
    local duration=0
    for i=0,keys:size()-1 do duration=math.max(duration,keys:get(i).time) end
    models:addAnimationClip(self.name,AnimationClip.new(duration,keys,self.name,true))
end
function runtime:reset()
    self.name=tostring(self)
    self.commands:clear()
end
api.registerScriptType(kind,RuntimeAnimationScript.new)
local manager=getScriptManager()
function manager:getRuntimeAnimationScript(name) return api.findScript(kind,name) end
function manager:getAllRuntimeAnimationScripts() return ArrayList.new(api.listScripts(kind)) end
"#;
