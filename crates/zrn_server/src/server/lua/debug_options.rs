//! Detached option groups. Debug-only entries retain their defaults in
//! production mode. No local configuration or runtime flags are modified.
use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(OPTIONS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}
const OPTIONS:&str=r#"
local api=...
local g,opt={},{}
local children=setmetatable({},{__mode='k'})
local meta={__index=g,__metatable=false}
local function make(label)
    local v=setmetatable({name=label,full=label},meta)
    children[v]=ArrayList.new()
    return v
end
local root=make('DebugOptions')
local flat=ArrayList.new()
DebugOptions={instance=root}
function getDebugOptions() return root end
local function attach(parent,name,debug,initial)
    local v=BooleanConfigOption.new(name,initial)
    local read=v.getValue
    v.full,v.name,v.debugOnly=name,name,debug
    function v:getValue()
        if self.debugOnly and not getCore():getDebug() then return self:getDefaultValue() end
        return read(self)
    end
    function v:isDebugOnly() return self.debugOnly end
    function v:getName() return self.full end
    function v:getParent() return self.parent end
    function v:onFullPathChanged() self.full=self.parent and self.parent:getCombinedName(self.name) or self.name end
    function v:setParent(p) self.parent=p self:onFullPathChanged() end
    if parent then parent:addChild(v) end
    return v
end
BooleanDebugOption=opt
function opt.new(name,debug,initial) return attach(nil,name,debug,initial) end
function opt.newOption(group,name,value) return attach(group,name,false,value) end
function opt.newDebugOnlyOption(group,name,value) return attach(group,name,true,value) end
g.newOption,g.newDebugOnlyOption=opt.newOption,opt.newDebugOnlyOption
function g:newOptionGroup(v) self:addChild(v) return v end
function g:getGroupName(name)
    return name or (self.name:gsub('OG$',''))
end
function g:getName() return self.full end
function g:getParent() return self.parent end
function g:getCombinedName(name)
    if self==root or not self.full:find('%S') then return name end
    return self.full..'.'..name
end
function g:onFullPathChanged()
    assert(self~=root,'cannot reparent the option root')
    local full=self.parent and self.parent:getCombinedName(self.name) or self.name
    if full==self.full then return end
    self.full=full
    local list=children[self]
    for i=0,list:size()-1 do list:get(i):onFullPathChanged() end
end
local function verify(group,child)
    assert(child and child~=root,'invalid option child')
    while group do
        assert(group~=child,'recursive option group')
        group=group.parent
    end
end
function g:setParent(parent)
    verify(parent,self)
    if self.parent and self.parent~=parent then children[self.parent]:remove(self) end
    self.parent=parent
    self:onFullPathChanged()
end
function g:getChildren()
    if self==root then return PZUnmodifiableList.wrap(flat) end
    return children[self]
end
function g:addChild(child)
    verify(self,child)
    local list=children[self]
    if list:contains(child) then return end
    list:add(child)
    child:setParent(self)
    self:onChildAdded(child)
end
function g:removeChild(child)
    local list=children[self]
    if list:contains(child) then list:remove(child) child:setParent(nil) end
end
function g:addDescendantOptions(owner)
    local list=children[owner]
    for i=0,list:size()-1 do self:addOption(list:get(i)) end
end
function g:addOption(v)
    if children[v] then self:addDescendantOptions(v)
    elseif v.isDebugOnly then flat:add(v) end
end
function g:onChildAdded(child) self:onDescendantAdded(child) end
function g:onDescendantAdded(child)
    if self==root then self:addOption(child)
    elseif self.parent then self.parent:onDescendantAdded(child) end
end
function root:getOptionByName(name)
    for i=0,flat:size()-1 do
        local v=flat:get(i)
        if v:getName()==name then return v end
    end
end
function root:getOptionCount() return flat:size() end
function root:getOptionByIndex(index) return flat:get(index) end
function root:getBoolean(key)
    local v=self:getOptionByName(key)
    return v~=nil and v:getValue()
end
function root:setBoolean(key,flag)
    local v=self:getOptionByName(key)
    if v then v:setValue(flag) end
end
OptionGroup={}
function OptionGroup.new(parent,name)
    local result=make(name or 'OptionGroup')
    if parent then parent:addChild(result) end
    return result
end
function OptionGroup.getCombinedName(parent,name) return parent and parent:getCombinedName(name) or name end
local function group(parent,field,name) parent[field]=OptionGroup.new(parent,name) end
local function option(parent,field,name,debug,value) parent[field]=attach(parent,name,debug,value) end
group(root,'asset','Asset')
option(root.asset,'slowLoad','SlowLoad',false,false)
option(root.asset,'checkItemTexAndNames','CheckItemTexAndNames',false,false)
group(root,'collideWithObstacles','CollideWithObstacles')
group(root.collideWithObstacles,'debug','Debug')
option(root.collideWithObstacles.debug,'slideAwayFromWalls','SlideAwayFromWalls',true,true)
group(root.collideWithObstacles,'render','Render')
option(root.collideWithObstacles.render,'radius','Radius',true,false)
option(root.collideWithObstacles.render,'obstacles','Obstacles',true,false)
option(root.collideWithObstacles.render,'normals','Normals',true,false)
group(root,'deadBodyAtlas','DeadBodyAtlas')
option(root.deadBodyAtlas,'render','Render',false,false)
group(root,'worldItemAtlas','WorldItemAtlas')
option(root.worldItemAtlas,'enable','Enable',true,true)
option(root.worldItemAtlas,'render','Render',true,false)
option(root,'debugScenarioForceLaunch','DebugScenario.ForceLaunch',false,false)
option(root,'mechanicsRenderHitbox','Mechanics.Render.Hitbox',false,false)
option(root,'joypadRenderUi','Joypad.Render.UI',true,false)
option(root,'joypadRenderUiNavigation','Joypad.Render.UINavigation',true,false)
group(root,'model','Model')
group(root.model,'render','Render')
option(root.model.render,'limitTextureSize','LimitTextureSize',false,true)
option(root.model.render,'attachments','Attachments',false,false)
option(root.model.render,'axis','Axis',false,false)
option(root.model.render,'bones','Bones',false,false)
option(root.model.render,'bounds','Bounds',false,false)
option(root.model.render,'forceAlphaOne','ForceAlphaOne',true,false)
option(root.model.render,'lights','Lights',false,false)
option(root.model.render,'muzzleFlash','MuzzleFlash',false,false)
option(root.model.render,'skipVehicles','SkipVehicles',false,false)
option(root.model.render,'wireframe','Wireframe',false,false)
option(root.model,'forceSkeleton','Force.Skeleton',false,false)
option(root,'modRenderLoaded','Mod.Render.Loaded',true,false)
option(root,'pathfindPathToMouseAllowCrawl','Pathfind.PathToMouse.AllowCrawl',false,false)
option(root,'pathfindPathToMouseAllowThump','Pathfind.PathToMouse.AllowThump',false,false)
option(root,'pathfindPathToMouseEnable','Pathfind.PathToMouse.Enable',false,false)
option(root,'pathfindPathToMouseIgnoreCrawlCost','Pathfind.PathToMouse.IgnoreCrawlCost',false,false)
option(root,'pathfindPathToMouseRenderSuccessors','Pathfind.PathToMouse.RenderSuccessors',false,false)
option(root,'pathfindRenderChunkRegions','Pathfind.Render.ChunkRegions',false,false)
option(root,'pathfindRenderPath','Pathfind.Render.Path',false,false)
option(root,'pathfindRenderWaiting','Pathfind.Render.Waiting',false,false)
option(root,'pathfindSmoothPlayerPath','Pathfind.SmoothPlayerPath',false,true)
option(root,'pathfindUseNativeCode','Pathfind.UseNativeCode',false,true)
option(root,'pathfindBorderFinder','Pathfind.BorderFinder',false,false)
option(root,'threadPathfinding','Threading.Pathfinding',false,false)
option(root,'physicsRender','Physics.Render',false,false)
option(root,'physicsRenderPlayerLevelOnly','Physics.Render.PlayerLevelOnly',false,false)
option(root,'physicsRenderBallisticsControllers','Physics.Debug.Render.BallisticsControllers',false,false)
option(root,'physicsRenderBallisticsTargets','Physics.Debug.Render.BallisticsTargets',false,false)
option(root,'pathfindRenderClusters','Pathfind.Render.Clusters',false,false)
option(root,'pathfindRenderConnections','Pathfind.Render.Connections',false,false)
option(root,'pathfindRenderCrawling','Pathfind.Render.Crawling',false,false)
option(root,'pathfindRenderLineClearCollide','Pathfind.Render.LineClearCollide',false,false)
option(root,'pathfindRenderNodes','Pathfind.Render.Nodes',false,false)
option(root,'tooltipInfo','Tooltip.Info',false,false)
option(root,'tooltipAttributes','Tooltip.Attributes',true,false)
option(root,'tooltipModName','Tooltip.ModName',true,false)
option(root,'translationPrefix','Translation.Prefix',false,false)
option(root,'uiRenderOutline','UI.Render.Outline',false,false)
option(root,'uiDebugConsoleStartVisible','UI.DebugConsole.StartVisible',false,true)
option(root,'uiDebugConsoleDebugLog','UI.DebugConsole.DebugLog',false,true)
option(root,'uiDebugConsoleEchoCommand','UI.DebugConsole.EchoCommand',false,true)
option(root,'uiDisableLogoState','UI.DisableLogoState',true,true)
option(root,'uiDisableWelcomeMessage','UI.DisableWelcomeMessage',false,false)
option(root,'uiHideDebugContextMenuOptions','UI.HideDebugContextMenuOptions',false,false)
option(root,'uiShowResearchableEtc','UI.UIShowResearchableEtc',false,true)
option(root,'uiShowContextMenuReportOptions','UI.uiShowContextMenuReportOptions',false,true)
option(root,'vehicleCycleColor','Vehicle.CycleColor',true,false)
option(root,'vehicleRenderBlood0','Vehicle.Render.Blood0',true,false)
option(root,'vehicleRenderBlood50','Vehicle.Render.Blood50',true,false)
option(root,'vehicleRenderBlood100','Vehicle.Render.Blood100',true,false)
option(root,'vehicleRenderDamage0','Vehicle.Render.Damage0',true,false)
option(root,'vehicleRenderDamage1','Vehicle.Render.Damage1',true,false)
option(root,'vehicleRenderDamage2','Vehicle.Render.Damage2',true,false)
option(root,'vehicleRenderRust0','Vehicle.Render.Rust0',true,false)
option(root,'vehicleRenderRust50','Vehicle.Render.Rust50',true,false)
option(root,'vehicleRenderRust100','Vehicle.Render.Rust100',true,false)
option(root,'vehicleRenderOutline','Vehicle.Render.Outline',false,false)
option(root,'vehicleRenderArea','Vehicle.Render.Area',false,false)
option(root,'vehicleRenderAuthorizations','Vehicle.Render.Authorizations',false,false)
option(root,'vehicleRenderInterpolateBuffer','Vehicle.Render.InterpolateBuffer',false,false)
option(root,'vehicleRenderAttackPositions','Vehicle.Render.AttackPositions',false,false)
option(root,'vehicleRenderExit','Vehicle.Render.Exit',false,false)
option(root,'vehicleRenderIntersectedSquares','Vehicle.Render.IntersectedSquares',false,false)
option(root,'vehicleRenderTrailerPositions','Vehicle.Render.TrailerPositions',true,false)
option(root,'vehicleRenderVelocity','Vehicle.Render.Velocity',true,false)
option(root,'vehicleSpawnEverywhere','Vehicle.Spawn.Everywhere',true,false)
option(root,'ambientWallEmittersRender','Sound.AmbientWallEmitters.Render',true,false)
option(root,'worldSoundRender','Sound.WorldSound.Render',false,false)
option(root,'objectAmbientEmitterRender','Sound.ObjectAmbientEmitter.Render',true,false)
option(root,'parameterInsideRender','Sound.ParameterInside.Render',true,false)
option(root,'zombieVocalsRender','Sound.ZombieVocals.Render',true,false)
option(root,'lightingRender','Lighting.Render',false,false)
option(root,'skyboxShow','Skybox.Show',false,false)
option(root,'worldStreamerSlowLoad','WorldStreamer.SlowLoad',false,false)
option(root,'debugDrawSkipVboDraw','DebugDraw.SkipVBODraw',false,false)
option(root,'debugDrawSkipDrawNonSkinnedModel','DebugDraw.SkipDrawNonSkinnedModel',false,false)
option(root,'debugDrawSkipWorldShading','DebugDraw.SkipWorldShading',false,false)
option(root,'debugDrawFishingZones','DebugDraw.FishingZones',false,false)
option(root,'gameProfilerEnabled','GameProfiler.Enabled',false,false)
option(root,'gameTimeSpeedHalf','GameTime.Speed.Half',false,false)
option(root,'gameTimeSpeedQuarter','GameTime.Speed.Quarter',false,false)
option(root,'gameTimeSpeedEighth','GameTime.Speed.Eighth',false,false)
option(root,'freezeTimeOfDay','GameTime.TimeOfDay.Freeze',false,false)
option(root,'thumpableResetCurrentCellWindows','Thumpable.IsoWindow.ResetCurrentCellWindows',true,false)
option(root,'worldChunkMap5x5','World.ChunkMap.5x5',true,false)
option(root,'worldChunkMap7x7','World.ChunkMap.7x7',true,false)
option(root,'worldChunkMap9x9','World.ChunkMap.9x9',true,false)
option(root,'worldChunkMap11x11','World.ChunkMap.11x11',true,false)
option(root,'worldChunkMap13x13','World.ChunkMap.13x13',true,false)
option(root,'zombieRenderCanCrawlUnderVehicle','Zombie.Render.CanCrawlUnderVehicle',true,false)
option(root,'zombieRenderFakeDead','Zombie.Render.FakeDead',true,false)
option(root,'zombieRenderMemory','Zombie.Render.Memory',true,false)
option(root,'zombieRenderThump','Zombie.Render.Thump',true,false)
option(root,'zombieRenderViewDistance','Zombie.Render.ViewDistance',true,false)
option(root,'zombieOutfitRandom','Zombie.Outfit.Random',true,false)
option(root,'entityDebugUi','Entity.DebugUI',true,true)
option(root,'zombieImposterRendering','Zombie.Imposter.RenderImposters',true,false)
option(root,'zombieBlendPreview','Zombie.Imposter.PreviewBlend',true,false)
option(root,'zombieImposterPreview','Zombie.Imposter.PreviewCard',true,false)
option(root,'zombieImposterBlend','Zombie.Imposter.Blend',true,false)
option(root,'zombieAnimationDelay','Zombie.Animation.DelayInvisible',true,true)
option(root,'zombieRenderInstanced','Zombie.Render.Instanced',true,false)
option(root,'newedDebugOnlyOption','Instancing.Buffer.Copy',true,false)
option(root,'threadLighting','Threading.Lighting',false,false)
option(root,'lightingSplitUpdate','Lighting.SplitUpdate',true,false)
option(root,'threadAmbient','Threading.Ambient',false,false)
option(root,'displayVisibilityPolygon','Visibility.DisplayLines',true,false)
option(root,'useNewVisibility','Visibility.UseNew',false,true)
option(root,'previewTiles','Visibility.PreviewTiles',true,false)
option(root,'cheapOcclusionCount','FBORenderLevels.CheapOcclusionCount',false,true)
option(root,'threadGridStacks','Threading.RecalculateGridStacks',false,false)
option(root,'threadSound','Threading.Sound',false,false)
option(root,'threadWorld','Threading.World',false,false)
option(root,'threadModelSlotInit','Threading.ModelSlotInit',false,true)
option(root,'threadAnimation','Threading.Animation',false,false)
option(root,'delayObjectRender','Rendering.DelayObjects',false,false)
option(root,'renderTreeSeen','Rendering.TreeSeen',false,false)
group(root,'checks','Checks')
option(root.checks,'boundShader','BoundShader',true,false)
option(root.checks,'boundTextures','BoundTextures',true,false)
option(root.checks,'luaOwnerThread','LuaOwnerThread',true,true)
option(root.checks,'objectPoolContains','ObjectPool.Contains',true,false)
option(root.checks,'slowLuaEvents','SlowLuaEvents',true,false)
group(root,'isoSprite','IsoSprite')
option(root.isoSprite,'renderSprites','Render.Sprites',true,true)
option(root.isoSprite,'renderModels','Render.Models',true,true)
option(root.isoSprite,'movingObjectEdges','Render.MovingObjectEdges',true,false)
option(root.isoSprite,'dropShadowEdges','Render.DropShadowEdges',true,false)
option(root.isoSprite,'nearestMagFilterAtMinZoom','Render.NearestMagFilterAtMinZoom',true,true)
option(root.isoSprite,'itemHeight','Render.ItemHeight',true,false)
option(root.isoSprite,'surface','Render.Surface',true,false)
option(root.isoSprite,'textureWrapClampToEdge','Render.TextureWrap.ClampToEdge',true,false)
option(root.isoSprite,'textureWrapRepeat','Render.TextureWrap.Repeat',true,false)
option(root.isoSprite,'forceLinearMagFilter','Render.ForceLinearMagFilter',true,false)
option(root.isoSprite,'forceNearestMagFilter','Render.ForceNearestMagFilter',true,false)
option(root.isoSprite,'forceNearestMipMapping','Render.ForceNearestMipMapping',true,false)
option(root.isoSprite,'characterMipmapColors','Render.CharacterMipmapColors',true,false)
option(root.isoSprite,'worldMipmapColors','Render.WorldMipmapColors',true,false)
group(root,'offscreenBuffer','OffscreenBuffer')
option(root.offscreenBuffer,'render','Render',true,true)
group(root,'terrain','Terrain')
group(root.terrain,'renderTiles','RenderTiles')
option(root.terrain.renderTiles,'enable','Enable',true,true)
option(root.terrain.renderTiles,'newRender','NewRender',true,true)
option(root.terrain.renderTiles,'shadows','Shadows',true,true)
option(root.terrain.renderTiles,'bloodDecals','BloodDecals',true,true)
option(root.terrain.renderTiles,'water','Water',true,true)
option(root.terrain.renderTiles,'waterShore','WaterShore',true,true)
option(root.terrain.renderTiles,'waterBody','WaterBody',true,true)
option(root.terrain.renderTiles,'lua','Lua',true,true)
option(root.terrain.renderTiles,'vegetationCorpses','VegetationCorpses',true,true)
option(root.terrain.renderTiles,'minusFloorCharacters','MinusFloorCharacters',true,true)
option(root.terrain.renderTiles,'renderGridSquares','RenderGridSquares',true,true)
option(root.terrain.renderTiles,'renderSprites','RenderSprites',true,true)
option(root.terrain.renderTiles,'overlaySprites','OverlaySprites',true,true)
option(root.terrain.renderTiles,'attachedAnimSprites','AttachedAnimSprites',true,true)
option(root.terrain.renderTiles,'attachedChildren','AttachedChildren',true,true)
option(root.terrain.renderTiles,'attachedWallBloodSplats','AttachedWallBloodSplats',true,true)
option(root.terrain.renderTiles,'useShaders','UseShaders',false,true)
option(root.terrain.renderTiles,'highContrastBg','HighContrastBg',true,false)
option(root.terrain.renderTiles,'cutaway','Cutaway',true,true)
option(root.terrain.renderTiles,'forceFullAlpha','ForceFullAlpha',true,false)
option(root.terrain.renderTiles,'renderContainerHighlight','RenderContainerHighlight',true,true)
group(root.terrain.renderTiles,'isoGridSquare','IsoGridSquare')
option(root.terrain.renderTiles.isoGridSquare,'renderMinusFloor','RenderMinusFloor',true,true)
option(root.terrain.renderTiles.isoGridSquare,'doorsAndWalls','DoorsAndWalls',true,true)
option(root.terrain.renderTiles.isoGridSquare,'doorsAndWallsSimpleLighting','DoorsAndWallsSL',true,true)
option(root.terrain.renderTiles.isoGridSquare,'objects','Objects',true,true)
option(root.terrain.renderTiles.isoGridSquare,'meshCutDown','MeshCutDown',true,true)
option(root.terrain.renderTiles.isoGridSquare,'isoPadding','IsoPadding',true,true)
option(root.terrain.renderTiles.isoGridSquare,'isoPaddingDeDiamond','IsoPaddingDeDiamond',true,true)
option(root.terrain.renderTiles.isoGridSquare,'isoPaddingAttached','IsoPaddingAttached',true,true)
option(root.terrain.renderTiles.isoGridSquare,'shoreFade','ShoreFade',true,true)
group(root.terrain.renderTiles.isoGridSquare,'walls','Walls')
option(root.terrain.renderTiles.isoGridSquare.walls,'nw','NW',true,true)
option(root.terrain.renderTiles.isoGridSquare.walls,'w','W',true,true)
option(root.terrain.renderTiles.isoGridSquare.walls,'n','N',true,true)
option(root.terrain.renderTiles.isoGridSquare.walls,'render','Render',true,true)
option(root.terrain.renderTiles.isoGridSquare.walls,'lighting','Lighting',true,true)
option(root.terrain.renderTiles.isoGridSquare.walls,'lightingDebug','LightingDebug',true,false)
option(root.terrain.renderTiles.isoGridSquare.walls,'lightingOldDebug','LightingOldDebug',true,false)
option(root.terrain.renderTiles.isoGridSquare.walls,'attachedSprites','AttachedSprites',true,true)
group(root.terrain.renderTiles.isoGridSquare,'floor','Floor')
option(root.terrain.renderTiles.isoGridSquare.floor,'lighting','Lighting',true,true)
option(root.terrain.renderTiles.isoGridSquare.floor,'lightingOld','LightingOld',true,false)
option(root.terrain.renderTiles.isoGridSquare.floor,'lightingDebug','LightingDebug',true,false)
group(root,'weather','Weather')
option(root.weather,'fog','Fog',true,true)
option(root.weather,'fx','Fx',true,true)
option(root.weather,'snow','Snow',true,true)
option(root.weather,'showUsablePuddles','ShowUsablePuddles',true,false)
option(root.weather,'waterPuddles','WaterPuddles',true,true)
group(root,'animation','Animation')
group(root.animation,'animLayer','AnimLayer')
option(root.animation.animLayer,'logStateChanges','Debug.LogStateChanges',true,false)
option(root.animation.animLayer,'allowAnimNodeOverride','Debug.AllowAnimNodeOverride',true,false)
option(root.animation.animLayer,'logNodeConditions','Debug.LogNodeConditions',true,false)
group(root.animation,'sharedSkeles','SharedSkeles')
option(root.animation.sharedSkeles,'enabled','Enabled',true,true)
option(root.animation.sharedSkeles,'allowLerping','AllowLerping',true,true)
option(root.animation,'dancingDoors','DancingDoors',true,false)
option(root.animation,'debug','Debug',true,false)
option(root.animation,'disableRagdolls','DisableRagdolls',true,false)
option(root.animation,'allowEarlyTransitionOut','AllowEarlyTransitionOut',true,true)
option(root.animation,'animRenderPicker','Render.Picker',true,false)
option(root.animation,'blendUseFbx','BlendUseFbx',true,false)
option(root.animation,'disableAnimationBlends','DisableAnimationBlends',true,false)
group(root,'character','Character')
option(root.character,'createAllOutfits','Create.AllOutfits',false,false)
group(root.character,'debug','Debug')
group(root.character.debug,'render','Render')
option(root.character.debug.render,'aimCone','AimCone',true,false)
option(root.character.debug.render,'angle','Angle',true,false)
option(root.character.debug.render,'deferredMovement','DeferredMovement',true,false)
option(root.character.debug.render,'deferredAngles','DeferredRotation',true,false)
option(root.character.debug.render,'translationData','Translation_Data',true,false)
option(root.character.debug.render,'bip01','Bip01',true,false)
option(root.character.debug.render,'primaryHandBone','HandBones.Primary',true,false)
option(root.character.debug.render,'secondaryHandBone','HandBones.Secondary',true,false)
option(root.character.debug.render,'skipCharacters','SkipCharacters',true,false)
option(root.character.debug.render,'vision','Vision',true,false)
option(root.character.debug.render,'displayRoomAndZombiesZone','DisplayRoomAndZombiesZone',true,false)
option(root.character.debug.render,'fmodRoomType','FMODRoomType',true,false)
option(root.character.debug.render,'carStopDebug','CarStopDebug',true,false)
option(root.character.debug.render,'meleeOutline','MeleeOutline',true,false)
option(root.character.debug.render,'aimVector','AimVector',true,false)
option(root.character.debug.render,'climbRope','ClimbRope',true,false)
option(root.character.debug.render,'explosionHitDirection','ExplosionHitDirection',true,false)
group(root.character.debug,'animate','Animate')
option(root.character.debug.animate,'deferredRotationsOnly','DeferredRotationsOnly',true,false)
option(root.character.debug.animate,'noBoneMasks','NoBoneMasks',true,false)
option(root.character.debug.animate,'noBoneTwists','NoBoneTwists',true,false)
option(root.character.debug.animate,'alwaysAimTwist','AlwaysAimTwist',true,false)
option(root.character.debug.animate,'zeroCounterRotationBone','ZeroCounterRotation',true,false)
option(root.character.debug.animate,'keepAtOrigin','KeepAtOrigin',true,true)
option(root.character.debug,'registerDebugVariables','DebugVariables',true,false)
option(root.character.debug,'alwaysTripOverFence','AlwaysTripOverFence',true,false)
option(root.character.debug,'playSoundWhenInvisible','PlaySoundWhenInvisible',true,false)
option(root.character.debug,'updateAlpha','UpdateAlpha',true,true)
option(root.character.debug,'updateAlphaEighthSpeed','UpdateAlphaEighthSpeed',true,false)
option(root.character.debug,'alwaysHitTarget','AlwaysHitTarget',true,false)
option(root.character.debug,'useNewClimbingCalculations','UseNewClimbingCalculations',true,false)
group(root,'fboRenderChunk','FBORenderDebugOptions')
option(root.fboRenderChunk,'bulletTracers','BulletTracers',true,false)
option(root.fboRenderChunk,'combinedFbo','CombinedFBO',true,false)
option(root.fboRenderChunk,'corpsesInChunkTexture','CorpsesInChunkTexture',true,false)
option(root.fboRenderChunk,'fixJigglyModels','FixJigglyModels',true,true)
option(root.fboRenderChunk,'highResChunkTextures','HighResChunkTextures',true,false)
option(root.fboRenderChunk,'forceAlphaAndTargetOne','ForceAlphaAndTargetOne',true,false)
option(root.fboRenderChunk,'forceAlphaToTarget','ForceAlphaToTarget',true,false)
option(root.fboRenderChunk,'forceSkyLightLevel','ForceSkyLightLevel',true,false)
option(root.fboRenderChunk,'itemsInChunkTexture','ItemsInChunkTexture',true,false)
option(root.fboRenderChunk,'mipMaps','MipMaps',true,true)
option(root.fboRenderChunk,'nolighting','NoLighting',true,false)
option(root.fboRenderChunk,'renderChunkTextures','RenderChunkTextures',true,true)
option(root.fboRenderChunk,'renderMustSeeSquares','RenderMustSeeSquares',true,false)
option(root.fboRenderChunk,'renderTranslucentFloor','RenderTranslucentFloor',true,true)
option(root.fboRenderChunk,'renderTranslucentNonFloor','RenderTranslucentNonFloor',true,true)
option(root.fboRenderChunk,'renderVisionPolygon','RenderVisionPolygon',true,true)
option(root.fboRenderChunk,'renderWallLines','RenderWallLines',true,false)
option(root.fboRenderChunk,'renderWaterFlow','RenderWaterFlow',true,false)
option(root.fboRenderChunk,'seamFix1','SeamFix1',true,false)
option(root.fboRenderChunk,'seamFix2','SeamFix2',true,true)
option(root.fboRenderChunk,'updateSquareLightInfo','UpdateSquareLightInfo',true,true)
option(root.fboRenderChunk,'useWeatherShader','UseWeatherShader',true,true)
group(root,'statistics','Statistics')
option(root.statistics,'displayAllDebugStatistics','DisplayAllDebugStats',true,false)
local scales=api.enumClass('zombie.SlowMotionMultiplier')
local values=scales.values()
local function offset(v,delta) return values[math.max(1,math.min(#values,1+v:ordinal()+delta))] end
for _,v in ipairs(values) do
    function v:getMultiplier() return 2^(-self:ordinal()) end
    function v:getHalfOf() return offset(self,1) end
    function v:getQuarterOf() return offset(self,2) end
    function v:getEighthOf() return offset(self,3) end
    function v:getDoubleOf() return offset(self,-1) end
end
function root:getSlowMotionMultiplier()
    local v=scales.ONE
    if self.gameTimeSpeedHalf:getValue() then v=v:getHalfOf() end
    if self.gameTimeSpeedQuarter:getValue() then v=v:getQuarterOf() end
    if self.gameTimeSpeedEighth:getValue() then v=v:getEighthOf() end
    return v
end
"#;
