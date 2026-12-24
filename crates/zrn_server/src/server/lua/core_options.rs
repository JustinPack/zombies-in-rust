//! Core config is script state only. Keep the original declaration order for
//! getOptionByIndex and omit the secondary (fake option) list from that index.
use super::{ChunkMode,Lua};
pub(super) fn install(lua:&Lua)->mlua::Result<()> {
    let float=lua.create_function(|_,n:f32| Ok(n))?;
    lua.load(PREFERENCES).set_mode(ChunkMode::Text).call::<()>(float)
}
const PREFERENCES:&str=r#"
local float=...
local core=getCore()
local all,fields={},{}
local function define(key,listed,value)
    fields[key]=value
    if listed then all[#all+1]=value end
end
function core:getOptionCount() return #all end
function core:getOptionByIndex(i) local v=all[i+1] assert(v,'option index out of bounds') return v end
local function accessor(name,key,fn,write)
    local opt=assert(fields[key])
    if write then core[name]=function(self,value) opt[fn](opt,value) end
    else core[name]=function(self) return opt[fn](opt) end end
end
define('optionReticleMode',true,IntegerConfigOption.new("reticleMode", 0, 1, 0))
define('optionShowAimTexture',true,BooleanConfigOption.new("showAimTexture", false))
define('optionShowReticleTexture',true,BooleanConfigOption.new("showReticleTexture", true))
define('optionShowValidTargetReticleTexture',true,BooleanConfigOption.new("showValidTargetReticleTexture", true))
define('optionAimTextureIndex',true,IntegerConfigOption.new("aimTextureIndex", 0, 17, 0))
define('optionReticleTextureIndex',true,IntegerConfigOption.new("reticleTextureIndex", 0, 6, 0))
define('optionValidTargetReticleTextureIndex',true,IntegerConfigOption.new("validTargetReticleTextureIndex", 0, 6, 3))
define('optionCrosshairTextureIndex',true,IntegerConfigOption.new("crosshairTextureIndex", 0, 2, 0))
define('optionMaxCrosshairOffset',true,IntegerConfigOption.new("maxCrosshairOffset", 0, 11, 5))
define('optionReticleCameraZoom',true,BooleanConfigOption.new("reticleCameraZoom", false))
define('optionTargetColor',true,ArrayConfigOption.new("targetColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "1.0,1.0,1.0"):setFixedSize(3))
define('optionNoTargetColor',true,ArrayConfigOption.new("noTargetColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "1.0,1.0,1.0"):setFixedSize(3))
define('optionObjectHighlightColor',true,ArrayConfigOption.new( "objHighlightColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "0.98,0.56,0.11" ):setFixedSize(3))
define('optionWorldItemHighlightColor',true,ArrayConfigOption.new( "worldItemHighlightColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "0.5,1.0, 1.0" ):setFixedSize(3))
define('optionWorkstationHighlightColor',true,ArrayConfigOption.new( "workstationHighlightColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "0.56,0.98,0.11" ):setFixedSize(3))
define('optionGoodHighlightColor',true,ArrayConfigOption.new( "goodHighlightColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "0.0,1.0,0.0" ):setFixedSize(3))
define('optionBadHighlightColor',true,ArrayConfigOption.new( "badHighlightColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", "1.0,0.0,0.0" ):setFixedSize(3))
define('isoCursorVisibility',true,IntegerConfigOption.new("iso_cursor", 0, 6, 5))
define('optionShowCursorWhileAiming',true,BooleanConfigOption.new("showCursorWhileAiming", false))
define('optionZoom',true,BooleanConfigOption.new("zoom", true))
define('optionFontSize',true,IntegerConfigOption.new("fontSize", 1, 6, 6))
define('optionMoodleSize',true,IntegerConfigOption.new("moodleSize", 1, 7, 7))
define('optionSidebarSize',true,IntegerConfigOption.new("sidebarSize", 1, 6, 6))
define('optionActionProgressBarSize',true,IntegerConfigOption.new("actionProgressBarSize", 1, 4, 1))
define('optionContextMenuFont',true,StringConfigOption.new("contextMenuFont", "Medium", {"Small", "Medium", "Large"}))
define('optionCodeFontSize',true,StringConfigOption.new("codeFontSize", "Medium", {"Small", "Medium", "Large"}))
define('optionInventoryFont',true,StringConfigOption.new("inventoryFont", "Medium", {"Small", "Medium", "Large"}))
define('optionInventoryContainerSize',true,IntegerConfigOption.new("inventoryContainerSize", 1, 3, 1))
define('optionTooltipFont',true,StringConfigOption.new("tooltipFont", "Small", {"Small", "Medium", "Large"}))
define('optionColorblindPatterns',true,BooleanConfigOption.new("colorblindPatterns", false))
define('optionEnableDyslexicFont',true,BooleanConfigOption.new("enableDyslexicFont", false))
define('optionDisableLightningDuringStorms',true,BooleanConfigOption.new("disableLightningDuringStorms", false))
define('optionMeasurementFormat',true,StringConfigOption.new("measurementsFormat", "Metric", {"Imperial", "Metric"}))
define('optionClockFormat',true,IntegerConfigOption.new("clockFormat", 1, 2, 1))
define('optionClockSize',true,IntegerConfigOption.new("clockSize", 1, 2, 2))
define('optionClock24Hour',true,BooleanConfigOption.new("clock24Hour", true))
define('optionVsync',true,BooleanConfigOption.new("vsync", false))
define('optionSoundVolume',true,IntegerConfigOption.new("soundVolume", 0, 10, 10))
define('optionMusicVolume',true,IntegerConfigOption.new("musicVolume", 0, 10, 10))
define('optionAmbientVolume',true,IntegerConfigOption.new("ambientVolume", 0, 10, 5))
define('optionJumpScareVolume',true,IntegerConfigOption.new("jumpScareVolume", 0, 10, 10))
define('optionMusicActionStyle',true,IntegerConfigOption.new("musicActionStyle", 1, 2, 1))
define('optionMusicLibrary',true,IntegerConfigOption.new("musicLibrary", 1, 3, 1))
define('optionVoiceEnable',true,BooleanConfigOption.new("voiceEnable", true))
define('optionVoiceMode',true,IntegerConfigOption.new("voiceMode", 1, 3, 3))
define('optionVoiceVadMode',true,IntegerConfigOption.new("voiceVADMode", 1, 4, 3))
define('optionVoiceAgcMode',true,IntegerConfigOption.new("voiceAGCMode", 1, 3, 2))
define('optionVoiceRecordDeviceName',true,StringConfigOption.new("voiceRecordDeviceName", "", 256))
define('optionVoiceVolumeMic',true,IntegerConfigOption.new("voiceVolumeMic", 0, 10, 10))
define('optionVoiceVolumePlayers',true,IntegerConfigOption.new("voiceVolumePlayers", 0, 10, 5))
define('optionVehicleEngineVolume',true,IntegerConfigOption.new("vehicleEngineVolume", 0, 10, 10))
define('optionStreamerMode',true,BooleanConfigOption.new("vehicleStreamerMode", false))
define('optionReloadDifficulty',true,IntegerConfigOption.new("reloadDifficulty", 1, 3, 2))
define('optionRackProgress',true,BooleanConfigOption.new("rackProgress", true))
define('optionBloodDecals',true,IntegerConfigOption.new("bloodDecals", 0, 10, 10))
define('optionFocusloss',true,BooleanConfigOption.new("focusloss", true))
define('optionMapViewPause',true,BooleanConfigOption.new("mapViewPause", true))
define('optionBorderlessWindow',true,BooleanConfigOption.new("borderless", false))
define('optionLockCursorToWindow',true,BooleanConfigOption.new("lockCursorToWindow", false))
define('optionTextureCompression',true,BooleanConfigOption.new("textureCompression", false))
define('optionModelTextureMipmaps',true,BooleanConfigOption.new("modelTextureMipmaps", false))
define('optionHighResPlacedItems',true,BooleanConfigOption.new("highResPlacedItems", true))
define('optionMaxTextureSize',true,IntegerConfigOption.new("maxTextureSize", 1, 4, 1))
define('optionMaxVehicleTextureSize',true,IntegerConfigOption.new("maxVehicleTextureSize", 1, 4, 2))
define('optionScreenFilter',true,StringConfigOption.new("screenFilter", "nearest", {"nearest", "linear"}))
define('optionZoomLevels2x',true,ArrayConfigOption.new("zoomLevels2x", IntegerConfigOption.new("element", 25, 250, 100), ";", ""))
define('optionEnableContentTranslations',true,BooleanConfigOption.new("contentTranslationsEnabled", true))
define('optionUiFbo',true,BooleanConfigOption.new("uiRenderOffscreen", true))
define('optionUiRenderFps',true,IntegerConfigOption.new("uiRenderFPS", 10, 120, 60))
define('optionRadialMenuKeyToggle',true,BooleanConfigOption.new("radialMenuKeyToggle", true))
define('optionReloadRadialInstant',true,BooleanConfigOption.new("reloadRadialInstant", false))
define('optionPanCameraWhileAiming',true,BooleanConfigOption.new("panCameraWhileAiming", true))
define('optionPanCameraWhileDriving',true,BooleanConfigOption.new("panCameraWhileDriving", false))
define('optionShowConnectionInfo',true,BooleanConfigOption.new("showConnectionInfo", false))
define('optionShowServerInfo',true,BooleanConfigOption.new("showServerInfo", false))
define('optionShowChatTimestamp',true,BooleanConfigOption.new("showChatTimestamp", false))
define('optionShowChatTitle',true,BooleanConfigOption.new("showChatTitle", false))
define('optionChatFontSize',true,StringConfigOption.new("chatFontSize", "medium", {"small", "medium", "large"}))
define('optionMinChatOpaque',true,DoubleConfigOption.new("minChatOpaque", 0.0, 1.0, 1.0))
define('optionMaxChatOpaque',true,DoubleConfigOption.new("maxChatOpaque", 0.0, 1.0, 1.0))
define('optionChatFadeTime',true,DoubleConfigOption.new("chatFadeTime", 0.0, 10.0, 0.0))
define('optionChatOpaqueOnFocus',true,BooleanConfigOption.new("chatOpaqueOnFocus", true))
define('optionTemperatureDisplayCelsius',true,BooleanConfigOption.new("temperatureDisplayCelsius", false))
define('optionDoVideoEffects',true,BooleanConfigOption.new("doVideoEffects", true))
define('optionDoWindSpriteEffects',true,BooleanConfigOption.new("doWindSpriteEffects", false))
define('optionDoDoorSpriteEffects',true,BooleanConfigOption.new("doDoorSpriteEffects", true))
define('optionDoContainerOutline',true,BooleanConfigOption.new("doContainerOutline", true))
define('optionRenderPrecipIndoors',true,BooleanConfigOption.new("renderPrecipIndoors", true))
define('optionPrecipitationSpeedMultiplier',true,DoubleConfigOption.new("precipitationSpeedMultiplier", 0.01, 1.0, 1.0))
define('optionAutoProneAtk',true,BooleanConfigOption.new("autoProneAtk", true))
define('option3dGroundItem',true,BooleanConfigOption.new("3DGroundItem", true))
define('optionRenderPrecipitation',true,IntegerConfigOption.new("renderPrecipitation", 1, 3, 1))
define('optionDblTapJogToSprint',true,BooleanConfigOption.new("dblTapJogToSprint", false))
define('optionMeleeOutline',true,BooleanConfigOption.new("meleeOutline", false))
define('optionCycleContainerKey',true,StringConfigOption.new( "cycleContainerKey", "shift", {"control", "shift", "control+shift", "command", "command+shift"} ))
define('optionDropItemsOnSquareCenter',true,BooleanConfigOption.new("dropItemsOnSquareCenter", false))
define('optionTimedActionGameSpeedReset',true,BooleanConfigOption.new("timedActionGameSpeedReset", true))
define('optionShoulderButtonContainerSwitch',true,IntegerConfigOption.new("shoulderButtonContainerSwitch", 1, 3, 1))
define('optionControllerButtonStyle',true,IntegerConfigOption.new("controllerButtonStyle", 1, 3, 1))
define('optionGamepadBindingPreset',true,StringConfigOption.new("gamepadBindingPreset", "Original"))
define('optionProgressBar',true,BooleanConfigOption.new("progressBar", false))
define('optionLanguageName',true,StringConfigOption.new("language", "", 64))
define('optionSingleContextMenu',true,ArrayConfigOption.new("singleContextMenu", BooleanConfigOption.new("element", false), ",", ""):setFixedSize(4))
define('optionCorpseShadows',true,BooleanConfigOption.new("corpseShadows", true))
define('optionSimpleClothingTextures',true,IntegerConfigOption.new("simpleClothingTextures", 1, 3, 1))
define('optionSimpleWeaponTextures',true,BooleanConfigOption.new("simpleWeaponTextures", false))
define('optionAutoDrink',true,BooleanConfigOption.new("autoDrink", true))
define('optionAutoRevealPrintMediaMapLocations',true,BooleanConfigOption.new("autoRevealPrintMediaMapLocations", false))
define('optionLeaveKeyInIgnition',true,BooleanConfigOption.new("leaveKeyInIgnition", false))
define('optionAutoWalkContainer',true,BooleanConfigOption.new("autoWalkContainer", false))
define('optionSearchModeOverlayEffect',true,IntegerConfigOption.new("searchModeOverlayEffect", 1, 4, 1))
define('optionIgnoreProneZombieRange',true,IntegerConfigOption.new("ignoreProneZombieRange", 1, 5, 2))
define('optionShowItemModInfo',true,BooleanConfigOption.new("showItemModInfo", true))
define('optionShowCraftingXp',true,BooleanConfigOption.new("showCraftingXP", true))
define('optionShowSurvivalGuide',true,BooleanConfigOption.new("showSurvivalGuide", true))
define('optionShowFirstAnimalZoneInfo',true,BooleanConfigOption.new("showFirstAnimalZoneInfo", true))
define('optionEnableLeftJoystickRadialMenu',true,BooleanConfigOption.new("enableLeftJoystickRadialMenu", true))
define('optionMacosIgnoreMouseWheelAcceleration',true,BooleanConfigOption.new("macosIgnoreMouseWheelAcceleration", true))
define('optionMacosMapHorizontalMouseWheelToVertical',true,BooleanConfigOption.new("macosMapHorizontalMouseWheelToVertical", true))
define('optionUsePhysicsHitReaction',true,BooleanConfigOption.new("usePhysicsHitReaction", true))
define('optionMaxActiveRagdolls',true,IntegerConfigOption.new("maxActiveRagdolls", 5, 60, 20))
define('optionWorldMapBrightness',true,DoubleConfigOption.new("worldMapBrightness", 0.0, 1.0, 1.0))
define('optionShowWelcomeMessage',true,BooleanConfigOption.new("showWelcomeMessage2", true))
define('showYourUsername',true,BooleanConfigOption.new("showYourUsername", true))
define('populateServerListOnStart',true,BooleanConfigOption.new("populateServerListOnStart", false))
define('optionMpTextColor',true,ArrayConfigOption.new("mpTextColor", DoubleConfigOption.new("element", 0.0, 1.0, 1.0), ",", ""):setFixedSize(3))
define('seenUpdateText',true,StringConfigOption.new("seenNews", "", 64))
define('toggleToAim',true,BooleanConfigOption.new("toggleToAim", false))
define('toggleToRun',true,BooleanConfigOption.new("toggleToRun", false))
define('toggleToSprint',true,BooleanConfigOption.new("toggleToSprint", true))
define('celsius',true,BooleanConfigOption.new("celsius", false))
define('perfSkyboxNew',true,IntegerConfigOption.new("perfSkybox", 0, 2, 1))
define('perfPuddlesNew',true,IntegerConfigOption.new("perfPuddles", 0, 3, 0))
define('perfReflectionsNew',true,BooleanConfigOption.new("bPerfReflections", true))
define('optionActiveControllerGuids',false,ArrayConfigOption.new("controller", StringConfigOption.new("element", "", 256), ",", ""):setMultiLine(true))
define('optionFogQuality',false,IntegerConfigOption.new("fogQuality", 0, 2, 0))
define('optionViewConeOpacity',false,IntegerConfigOption.new("viewConeOpacity", 0, 5, 3))
define('optionGotNewBelt',false,BooleanConfigOption.new("gotNewBelt", false))
define('optionLightingFps',false,IntegerConfigOption.new("lightFPS", 5, 60, 15))
define('optionLockFps',false,IntegerConfigOption.new("frameRate", 24, 244, 60))
define('optionPuddlesQuality',false,IntegerConfigOption.new("puddles", 0, 2, 0))
define('optionRiversideDone',false,BooleanConfigOption.new("riversideDone", false))
define('optionRosewoodSpawnDone',false,BooleanConfigOption.new("rosewoodSpawnDone", false))
define('optionScreenHeight',false,IntegerConfigOption.new("height", 0, 16384, 720))
define('optionScreenWidth',false,IntegerConfigOption.new("width", 0, 16384, 1280))
define('optionShowFirstTimeSearchTutorial',false,BooleanConfigOption.new("showFirstTimeSearchTutorial", true))
define('optionShowFirstTimeSneakTutorial',false,BooleanConfigOption.new("showFirstTimeSneakTutorial", true))
define('optionShownWelcomeMessageVersion',false,DoubleConfigOption.new("shownWelcomeMessageVersion", 0.0, 1000.0, 0.0))
define('optionTermsOfServiceVersion',false,IntegerConfigOption.new("termsOfServiceVersion", -1, 1000, -1))
define('optionTieredZombieUpdates',false,BooleanConfigOption.new("tieredZombieUpdates", true))
define('optionTutorialDone',false,BooleanConfigOption.new("tutorialDone", false))
define('optionUpdateSneakButton',false,BooleanConfigOption.new("updateSneakButton", true))
define('optionUncappedFps',false,BooleanConfigOption.new("uncappedFPS", true))
define('optionVehiclesWarningShow',false,BooleanConfigOption.new("vehiclesWarningShow", false))
define('optionWaterQuality',false,IntegerConfigOption.new("water", 0, 2, 0))
define('fullScreen',true,BooleanConfigOption.new("fullScreen", false))
define('autoZoom',true,ArrayConfigOption.new("autozoom", BooleanConfigOption.new("element", false), ",", ""):setFixedSize(4))
accessor('getOptionTieredZombieUpdates','optionTieredZombieUpdates','getValue',false)
accessor('getPerfSkybox','perfSkyboxNew','getValue',false)
accessor('setPerfSkybox','perfSkyboxNew','setValue',true)
accessor('getPerfReflections','perfReflectionsNew','getValue',false)
accessor('setPerfReflections','perfReflectionsNew','setValue',true)
accessor('getPerfPuddles','perfPuddlesNew','getValue',false)
accessor('setPerfPuddles','perfPuddlesNew','setValue',true)
accessor('isFullScreen','fullScreen','getValue',false)
accessor('getOptionZoom','optionZoom','getValue',false)
accessor('setOptionZoom','optionZoom','setValue',true)
accessor('getOptionVSync','optionVsync','getValue',false)
accessor('getOptionSoundVolume','optionSoundVolume','getValue',false)
accessor('getOptionMusicVolume','optionMusicVolume','getValue',false)
accessor('getOptionAmbientVolume','optionAmbientVolume','getValue',false)
accessor('getOptionJumpScareVolume','optionJumpScareVolume','getValue',false)
accessor('setOptionJumpScareVolume','optionJumpScareVolume','setValue',true)
accessor('getOptionMusicActionStyle','optionMusicActionStyle','getValue',false)
accessor('setOptionMusicActionStyle','optionMusicActionStyle','setValue',true)
accessor('getOptionMusicLibrary','optionMusicLibrary','getValue',false)
accessor('setOptionMusicLibrary','optionMusicLibrary','setValue',true)
accessor('getOptionVehicleEngineVolume','optionVehicleEngineVolume','getValue',false)
accessor('getOptionStreamerMode','optionStreamerMode','getValue',false)
accessor('setOptionStreamerMode','optionStreamerMode','setValue',true)
accessor('getOptionVoiceEnable','optionVoiceEnable','getValue',false)
accessor('getOptionVoiceMode','optionVoiceMode','getValue',false)
accessor('getOptionVoiceVADMode','optionVoiceVadMode','getValue',false)
accessor('getOptionVoiceAGCMode','optionVoiceAgcMode','getValue',false)
accessor('getOptionVoiceVolumeMic','optionVoiceVolumeMic','getValue',false)
accessor('getOptionVoiceVolumePlayers','optionVoiceVolumePlayers','getValue',false)
accessor('getOptionVoiceRecordDeviceName','optionVoiceRecordDeviceName','getValue',false)
accessor('setOptionReloadDifficulty','optionReloadDifficulty','setValue',true)
accessor('getOptionRackProgress','optionRackProgress','getValue',false)
accessor('setOptionRackProgress','optionRackProgress','setValue',true)
accessor('getOptionFontSize','optionFontSize','getValue',false)
accessor('setOptionFontSize','optionFontSize','setValue',true)
accessor('getOptionMoodleSize','optionMoodleSize','getValue',false)
accessor('setOptionMoodleSize','optionMoodleSize','setValue',true)
accessor('getOptionSidebarSize','optionSidebarSize','getValue',false)
accessor('setOptionSidebarSize','optionSidebarSize','setValue',true)
accessor('getOptionActionProgressBarSize','optionActionProgressBarSize','getValue',false)
accessor('setOptionActionProgressBarSize','optionActionProgressBarSize','setValue',true)
accessor('getOptionContextMenuFont','optionContextMenuFont','getValue',false)
accessor('setOptionContextMenuFont','optionContextMenuFont','setValue',true)
accessor('getOptionCodeFontSize','optionCodeFontSize','getValue',false)
accessor('getOptionInventoryFont','optionInventoryFont','getValue',false)
accessor('setOptionInventoryFont','optionInventoryFont','setValue',true)
accessor('getOptionInventoryContainerSize','optionInventoryContainerSize','getValue',false)
accessor('setOptionInventoryContainerSize','optionInventoryContainerSize','setValue',true)
accessor('getOptionTooltipFont','optionTooltipFont','getValue',false)
accessor('getOptionMeasurementFormat','optionMeasurementFormat','getValue',false)
accessor('setOptionMeasurementFormat','optionMeasurementFormat','setValue',true)
accessor('getOptionClockFormat','optionClockFormat','getValue',false)
accessor('getOptionClockSize','optionClockSize','getValue',false)
accessor('setOptionClockFormat','optionClockFormat','setValue',true)
accessor('setOptionClockSize','optionClockSize','setValue',true)
accessor('getOptionClock24Hour','optionClock24Hour','getValue',false)
accessor('setOptionClock24Hour','optionClock24Hour','setValue',true)
accessor('getOptionBloodDecals','optionBloodDecals','getValue',false)
accessor('setOptionBloodDecals','optionBloodDecals','setValue',true)
accessor('getOptionPauseOnFocusloss','optionFocusloss','getValue',false)
accessor('setOptionPauseOnFocusloss','optionFocusloss','setValue',true)
accessor('getOptionMapViewPause','optionMapViewPause','getValue',false)
accessor('setOptionMapViewPause','optionMapViewPause','setValue',true)
accessor('getOptionBorderlessWindow','optionBorderlessWindow','getValue',false)
accessor('setOptionBorderlessWindow','optionBorderlessWindow','setValue',true)
accessor('getOptionLockCursorToWindow','optionLockCursorToWindow','getValue',false)
accessor('setOptionLockCursorToWindow','optionLockCursorToWindow','setValue',true)
accessor('setOptionTextureCompression','optionTextureCompression','setValue',true)
accessor('getOptionHighResPlacedItems','optionHighResPlacedItems','getValue',false)
accessor('setOptionHighResPlacedItems','optionHighResPlacedItems','setValue',true)
accessor('getOptionMaxTextureSize','optionMaxTextureSize','getValue',false)
accessor('setOptionMaxTextureSize','optionMaxTextureSize','setValue',true)
accessor('getOptionMaxVehicleTextureSize','optionMaxVehicleTextureSize','getValue',false)
accessor('setOptionMaxVehicleTextureSize','optionMaxVehicleTextureSize','setValue',true)
accessor('getOptionModelTextureMipmaps','optionModelTextureMipmaps','getValue',false)
accessor('setOptionModelTextureMipmaps','optionModelTextureMipmaps','setValue',true)
accessor('getOptionZoomLevels2x','optionZoomLevels2x','getValueAsString',false)
accessor('getOptionScreenFilter','optionScreenFilter','getValue',false)
accessor('isOptionShowConnectionInfo','optionShowConnectionInfo','getValue',false)
accessor('setOptionShowConnectionInfo','optionShowConnectionInfo','setValue',true)
accessor('isOptionShowServerInfo','optionShowServerInfo','getValue',false)
accessor('setOptionShowServerInfo','optionShowServerInfo','setValue',true)
accessor('isOptionShowChatTimestamp','optionShowChatTimestamp','getValue',false)
accessor('setOptionShowChatTimestamp','optionShowChatTimestamp','setValue',true)
accessor('isOptionShowChatTitle','optionShowChatTitle','getValue',false)
accessor('getOptionChatFontSize','optionChatFontSize','getValue',false)
accessor('setOptionChatFontSize','optionChatFontSize','setValue',true)
accessor('setOptionShowChatTitle','optionShowChatTitle','setValue',true)
accessor('setOptionMinChatOpaque','optionMinChatOpaque','setValue',true)
accessor('setOptionMaxChatOpaque','optionMaxChatOpaque','setValue',true)
accessor('setOptionChatFadeTime','optionChatFadeTime','setValue',true)
accessor('getOptionChatOpaqueOnFocus','optionChatOpaqueOnFocus','getValue',false)
accessor('setOptionChatOpaqueOnFocus','optionChatOpaqueOnFocus','setValue',true)
accessor('getOptionTemperatureDisplayCelsius','optionTemperatureDisplayCelsius','getValue',false)
accessor('getOptionUIFBO','optionUiFbo','getValue',false)
accessor('getOptionMeleeOutline','optionMeleeOutline','getValue',false)
accessor('setOptionMeleeOutline','optionMeleeOutline','setValue',true)
accessor('getOptionUIRenderFPS','optionUiRenderFps','getValue',false)
accessor('setOptionUIRenderFPS','optionUiRenderFps','setValue',true)
accessor('setOptionRadialMenuKeyToggle','optionRadialMenuKeyToggle','setValue',true)
accessor('getOptionRadialMenuKeyToggle','optionRadialMenuKeyToggle','getValue',false)
accessor('setOptionReloadRadialInstant','optionReloadRadialInstant','setValue',true)
accessor('getOptionReloadRadialInstant','optionReloadRadialInstant','getValue',false)
accessor('setOptionPanCameraWhileAiming','optionPanCameraWhileAiming','setValue',true)
accessor('getOptionPanCameraWhileAiming','optionPanCameraWhileAiming','getValue',false)
accessor('setOptionPanCameraWhileDriving','optionPanCameraWhileDriving','setValue',true)
accessor('getOptionPanCameraWhileDriving','optionPanCameraWhileDriving','getValue',false)
accessor('getOptionCycleContainerKey','optionCycleContainerKey','getValue',false)
accessor('setOptionCycleContainerKey','optionCycleContainerKey','setValue',true)
accessor('getOptionDropItemsOnSquareCenter','optionDropItemsOnSquareCenter','getValue',false)
accessor('setOptionDropItemsOnSquareCenter','optionDropItemsOnSquareCenter','setValue',true)
accessor('getOptionTimedActionGameSpeedReset','optionTimedActionGameSpeedReset','getValue',false)
accessor('setOptionTimedActionGameSpeedReset','optionTimedActionGameSpeedReset','setValue',true)
accessor('getOptionShoulderButtonContainerSwitch','optionShoulderButtonContainerSwitch','getValue',false)
accessor('setOptionShoulderButtonContainerSwitch','optionShoulderButtonContainerSwitch','setValue',true)
accessor('getOptionControllerButtonStyle','optionControllerButtonStyle','getValue',false)
accessor('setOptionControllerButtonStyle','optionControllerButtonStyle','setValue',true)
accessor('setOptionGamepadBindingPreset','optionGamepadBindingPreset','setValue',true)
accessor('getOptionGamepadBindingPreset','optionGamepadBindingPreset','getValue',false)
accessor('getOptionAutoDrink','optionAutoDrink','getValue',false)
accessor('setOptionAutoDrink','optionAutoDrink','setValue',true)
accessor('getOptionAutoRevealPrintMediaMapLocations','optionAutoRevealPrintMediaMapLocations','getValue',false)
accessor('setOptionAutoRevealPrintMediaMapLocations','optionAutoRevealPrintMediaMapLocations','setValue',true)
accessor('getOptionAutoWalkContainer','optionAutoWalkContainer','getValue',false)
accessor('setOptionAutoWalkContainer','optionAutoWalkContainer','setValue',true)
accessor('getOptionCorpseShadows','optionCorpseShadows','getValue',false)
accessor('setOptionCorpseShadows','optionCorpseShadows','setValue',true)
accessor('getOptionLeaveKeyInIgnition','optionLeaveKeyInIgnition','getValue',false)
accessor('setOptionLeaveKeyInIgnition','optionLeaveKeyInIgnition','setValue',true)
accessor('getOptionSearchModeOverlayEffect','optionSearchModeOverlayEffect','getValue',false)
accessor('setOptionSearchModeOverlayEffect','optionSearchModeOverlayEffect','setValue',true)
accessor('getOptionSimpleClothingTextures','optionSimpleClothingTextures','getValue',false)
accessor('setOptionSimpleClothingTextures','optionSimpleClothingTextures','setValue',true)
accessor('getOptionSimpleWeaponTextures','optionSimpleWeaponTextures','getValue',false)
accessor('setOptionSimpleWeaponTextures','optionSimpleWeaponTextures','setValue',true)
accessor('getOptionIgnoreProneZombieRange','optionIgnoreProneZombieRange','getValue',false)
accessor('setOptionIgnoreProneZombieRange','optionIgnoreProneZombieRange','setValue',true)
accessor('isTutorialDone','optionTutorialDone','getValue',false)
accessor('setTutorialDone','optionTutorialDone','setValue',true)
accessor('isVehiclesWarningShow','optionVehiclesWarningShow','getValue',false)
accessor('setVehiclesWarningShow','optionVehiclesWarningShow','setValue',true)
accessor('getContentTranslationsEnabled','optionEnableContentTranslations','getValue',false)
accessor('setContentTranslationsEnabled','optionEnableContentTranslations','setValue',true)
accessor('isShowYourUsername','showYourUsername','getValue',false)
accessor('setShowYourUsername','showYourUsername','setValue',true)
accessor('isPopulateServerListOnStart','populateServerListOnStart','getValue',false)
accessor('setPopulateServerListOnStart','populateServerListOnStart','setValue',true)
accessor('getOptionColorblindPatterns','optionColorblindPatterns','getValue',false)
accessor('setOptionColorblindPatterns','optionColorblindPatterns','setValue',true)
accessor('getOptionEnableDyslexicFont','optionEnableDyslexicFont','getValue',false)
accessor('setOptionEnableDyslexicFont','optionEnableDyslexicFont','setValue',true)
accessor('getOptionDisableLightningDuringStorms','optionDisableLightningDuringStorms','getValue',false)
accessor('setOptionDisableLightningDuringStorms','optionDisableLightningDuringStorms','setValue',true)
accessor('getSeenUpdateText','seenUpdateText','getValue',false)
accessor('setSeenUpdateText','seenUpdateText','setValue',true)
accessor('isToggleToAim','toggleToAim','getValue',false)
accessor('setToggleToAim','toggleToAim','setValue',true)
accessor('isToggleToRun','toggleToRun','getValue',false)
accessor('setToggleToRun','toggleToRun','setValue',true)
accessor('isCelsius','celsius','getValue',false)
accessor('setCelsius','celsius','setValue',true)
accessor('isRiversideDone','optionRiversideDone','getValue',false)
accessor('setRiversideDone','optionRiversideDone','setValue',true)
accessor('getOptionDisplayAsCelsius','optionTemperatureDisplayCelsius','getValue',false)
accessor('setOptionDisplayAsCelsius','optionTemperatureDisplayCelsius','setValue',true)
accessor('getOptionDoVideoEffects','optionDoVideoEffects','getValue',false)
accessor('setOptionDoVideoEffects','optionDoVideoEffects','setValue',true)
accessor('getOptionDoWindSpriteEffects','optionDoWindSpriteEffects','getValue',false)
accessor('setOptionDoWindSpriteEffects','optionDoWindSpriteEffects','setValue',true)
accessor('getOptionDoDoorSpriteEffects','optionDoDoorSpriteEffects','getValue',false)
accessor('setOptionDoDoorSpriteEffects','optionDoDoorSpriteEffects','setValue',true)
accessor('getOptionDoContainerOutline','optionDoContainerOutline','getValue',false)
accessor('setOptionDoContainerOutline','optionDoContainerOutline','setValue',true)
accessor('setOptionUpdateSneakButton','optionUpdateSneakButton','setValue',true)
accessor('getOptionUpdateSneakButton','optionUpdateSneakButton','getValue',false)
accessor('isShowFirstTimeSneakTutorial','optionShowFirstTimeSneakTutorial','getValue',false)
accessor('setShowFirstTimeSneakTutorial','optionShowFirstTimeSneakTutorial','setValue',true)
accessor('getShownWelcomeMessageVersion','optionShownWelcomeMessageVersion','getValue',false)
accessor('setShownWelcomeMessageVersion','optionShownWelcomeMessageVersion','setValue',true)
accessor('isShowFirstTimeSearchTutorial','optionShowFirstTimeSearchTutorial','getValue',false)
accessor('setShowFirstTimeSearchTutorial','optionShowFirstTimeSearchTutorial','setValue',true)
accessor('getTermsOfServiceVersion','optionTermsOfServiceVersion','getValue',false)
accessor('setTermsOfServiceVersion','optionTermsOfServiceVersion','setValue',true)
accessor('setOptiondblTapJogToSprint','optionDblTapJogToSprint','setValue',true)
accessor('isOptiondblTapJogToSprint','optionDblTapJogToSprint','getValue',false)
accessor('isToggleToSprint','toggleToSprint','getValue',false)
accessor('setToggleToSprint','toggleToSprint','setValue',true)
accessor('getIsoCursorVisibility','isoCursorVisibility','getValue',false)
accessor('setIsoCursorVisibility','isoCursorVisibility','setValue',true)
accessor('getOptionShowCursorWhileAiming','optionShowCursorWhileAiming','getValue',false)
accessor('setOptionShowCursorWhileAiming','optionShowCursorWhileAiming','setValue',true)
accessor('gotNewBelt','optionGotNewBelt','getValue',false)
accessor('setGotNewBelt','optionGotNewBelt','setValue',true)
accessor('isRenderPrecipIndoors','optionRenderPrecipIndoors','getValue',false)
accessor('setRenderPrecipIndoors','optionRenderPrecipIndoors','setValue',true)
accessor('setOptionPrecipitationSpeedMultiplier','optionPrecipitationSpeedMultiplier','setValue',true)
accessor('setOptionProgressBar','optionProgressBar','setValue',true)
accessor('setOptionLanguageName','optionLanguageName','setValue',true)
accessor('getOptionLanguageName','optionLanguageName','getValue',false)
accessor('getOptionRenderPrecipitation','optionRenderPrecipitation','getValue',false)
accessor('setOptionRenderPrecipitation','optionRenderPrecipitation','setValue',true)
accessor('setOptionAutoProneAtk','optionAutoProneAtk','setValue',true)
accessor('isOptionAutoProneAtk','optionAutoProneAtk','getValue',false)
accessor('setOption3DGroundItem','option3dGroundItem','setValue',true)
accessor('isOption3DGroundItem','option3dGroundItem','getValue',false)
accessor('getOptionShowItemModInfo','optionShowItemModInfo','getValue',false)
accessor('setOptionShowItemModInfo','optionShowItemModInfo','setValue',true)
accessor('getOptionShowCraftingXP','optionShowCraftingXp','getValue',false)
accessor('setOptionShowCraftingXP','optionShowCraftingXp','setValue',true)
accessor('getOptionShowSurvivalGuide','optionShowSurvivalGuide','getValue',false)
accessor('setOptionShowSurvivalGuide','optionShowSurvivalGuide','setValue',true)
accessor('getOptionShowFirstAnimalZoneInfo','optionShowFirstAnimalZoneInfo','getValue',false)
accessor('setOptionShowFirstAnimalZoneInfo','optionShowFirstAnimalZoneInfo','setValue',true)
accessor('getOptionEnableLeftJoystickRadialMenu','optionEnableLeftJoystickRadialMenu','getValue',false)
accessor('setOptionEnableLeftJoystickRadialMenu','optionEnableLeftJoystickRadialMenu','setValue',true)
accessor('getOptionMacOSIgnoreMouseWheelAcceleration','optionMacosIgnoreMouseWheelAcceleration','getValue',false)
accessor('setOptionMacOSIgnoreMouseWheelAcceleration','optionMacosIgnoreMouseWheelAcceleration','setValue',true)
accessor('getOptionMacOSMapHorizontalMouseWheelToVertical','optionMacosMapHorizontalMouseWheelToVertical','getValue',false)
accessor('setOptionMacOSMapHorizontalMouseWheelToVertical','optionMacosMapHorizontalMouseWheelToVertical','setValue',true)
accessor('getOptionShowAimTexture','optionShowAimTexture','getValue',false)
accessor('setOptionShowAimTexture','optionShowAimTexture','setValue',true)
accessor('getOptionShowReticleTexture','optionShowReticleTexture','getValue',false)
accessor('setOptionShowReticleTexture','optionShowReticleTexture','setValue',true)
accessor('getOptionShowValidTargetReticleTexture','optionShowValidTargetReticleTexture','getValue',false)
accessor('setOptionShowValidTargetReticleTexture','optionShowValidTargetReticleTexture','setValue',true)
accessor('getOptionReticleMode','optionReticleMode','getValue',false)
accessor('setOptionReticleMode','optionReticleMode','setValue',true)
accessor('setOptionAimTextureIndex','optionAimTextureIndex','setValue',true)
accessor('getOptionAimTextureIndex','optionAimTextureIndex','getValue',false)
accessor('setOptionReticleTextureIndex','optionReticleTextureIndex','setValue',true)
accessor('getOptionReticleTextureIndex','optionReticleTextureIndex','getValue',false)
accessor('setOptionValidTargetReticleTextureIndex','optionValidTargetReticleTextureIndex','setValue',true)
accessor('getOptionValidTargetReticleTextureIndex','optionValidTargetReticleTextureIndex','getValue',false)
accessor('setOptionCrosshairTextureIndex','optionCrosshairTextureIndex','setValue',true)
accessor('getOptionCrosshairTextureIndex','optionCrosshairTextureIndex','getValue',false)
accessor('getOptionMaxCrosshairOffset','optionMaxCrosshairOffset','getValue',false)
accessor('setOptionMaxCrosshairOffset','optionMaxCrosshairOffset','setValue',true)
accessor('getOptionReticleCameraZoom','optionReticleCameraZoom','getValue',false)
accessor('setOptionReticleCameraZoom','optionReticleCameraZoom','setValue',true)
accessor('setOptionUsePhysicsHitReaction','optionUsePhysicsHitReaction','setValue',true)
accessor('getMaxActiveRagdolls','optionMaxActiveRagdolls','getValue',false)
accessor('setMaxActiveRagdolls','optionMaxActiveRagdolls','setValue',true)
accessor('getOptionWorldMapBrightness','optionWorldMapBrightness','getValue',false)
accessor('setOptionWorldMapBrightness','optionWorldMapBrightness','setValue',true)
accessor('getOptionShowWelcomeMessage','optionShowWelcomeMessage','getValue',false)
accessor('setOptionShowWelcomeMessage','optionShowWelcomeMessage','setValue',true)

function core:getDebug() return Core.debug end
Core.debug=false
-- Timing preferences are read by animations, context actions and fading.
-- They do not change native host pacing or select a video device.
do
    local settings={manualFrameSkips=0,waterQuality=0,puddlesQuality=0,newRoofHiding=true,
        lightingThread=true,lightingFps=15,auto3DZombies=false,interpolateAnims=true,animationSkip=1,
        modelLighting=true,zombieAnimationSpeedFalloffCount=6,zombieBonusFullspeedFalloff=3,
        baseStaticAnimFramerate=60,useFbos=false,numberZombiesBlended=20,fboRenderChunk=true,
        fogQuality=0,viewConeOpacity=3}
    local function instance() return setmetatable({},{__index=settings,__metatable=false}) end
    settings.new=instance
    settings.instance=instance()
    PerformanceSettings=settings
    function getPerformance() return settings.instance end
    local lock,uncapped=60,false
    function settings.getLockFPS() return lock end
    function settings.setLockFPS(n) lock=math.modf(n) end
    function settings:isFramerateUncapped() return uncapped end
    function settings:setFramerateUncapped(on) uncapped=on==true end
    function settings:getFramerate() return settings.getLockFPS() end
    function settings:setFramerate(n) settings.setLockFPS(n) end
    local choices={60,244,240,165,144,120,95,90,75,60,55,45,30,24}
    function core:setFramerate(index)
        settings.instance:setFramerateUncapped(index==1)
        if choices[index] then settings.setLockFPS(choices[index]) end
    end
    function settings:getUIRenderFPS()
        if UIManager and UIManager.useUiFbo then return core:getOptionUIRenderFPS() end
        return lock
    end
    function core:setOptionUIFBO(value) fields.optionUiFbo:setValue(value) end
    function settings:getNewRoofHiding() return settings.newRoofHiding end
    function settings:setNewRoofHiding(on) settings.newRoofHiding=on==true end
    local function bounded(key,field,lo,hi)
        settings['get'..key]=function() return settings[field] end
        settings['set'..key]=function(self,n)
            settings[field]=math.max(lo,math.min(hi,(math.modf(n))))
        end
    end
    bounded('LightingFPS','lightingFps',1,120)
    bounded('FogQuality','fogQuality',0,2)
    bounded('ViewConeOpacity','viewConeOpacity',0,5)
    -- Preserve the retired lighting-quality option's explicit contract.
    function settings:getLightingQuality() return 0 end
    function settings:setLightingQuality(_) end
    function settings:getWaterQuality() return settings.waterQuality end
    function settings:getPuddlesQuality() return settings.puddlesQuality end
    local water,puddles=IsoWater.getInstance(),IsoPuddles.getInstance()
    function water:applyWaterQuality()
        local v=settings.waterQuality
        if v==2 then IsoWater.isShaderEnable=false
        elseif v==0 or v==1 then IsoWater.isShaderEnable=true end
    end
    function puddles:applyPuddlesQuality()
        local v=core:getPerfPuddles()
        IsoPuddles.leakingPuddlesInTheRoom=v==0
        IsoPuddles.isShaderEnable=v~=3
    end
    function settings:setWaterQuality(v)
        settings.waterQuality=math.modf(v)
        water:applyWaterQuality()
    end
    function settings:setPuddlesQuality(v)
        v=math.modf(v)
        settings.puddlesQuality=v>=0 and v<=2 and v or 0
        puddles:applyPuddlesQuality()
    end
end
do
    -- These settings live only for this script VM. Host persistence and mod
    -- authorization never consult a value written through the script surface.
    local startup={}
    function core:getOptionOnStartup(name) return startup[name] end
    function core:setOptionOnStartup(name,v) startup[name]=v end
    function core:isDedicated() return isServer() end
    core.isInDebug=core.getDebug
    function core:getGitRevision() return '3d39148846' end
    function core:getVersion() return self:getGameAndBuildVersion()..' '..self:getGitRevision() end
    function Core.getMyDocumentFolder() return ZomboidFileSystem.instance:getCacheDir() end
    function Core.getTileScale() return 2 end
    function core:isOptionProgressBar() return true end
    core.getMyDocumentFolder,core.getTileScale=Core.getMyDocumentFolder,Core.getTileScale
    local foods={}
    function core:getPoisonousBerry() return foods.berry end
    function core:getPoisonousMushroom() return foods.mushroom end
    function core:setPoisonousBerry(v) foods.berry=v end
    function core:setPoisonousMushroom(v) foods.mushroom=v end
    -- The upper bound passed to Rand.Next is the final index and is exclusive.
    function core:initPoisonousBerry() self:setPoisonousBerry('Base.BerryGeneric'..(ZombRand(5)+1)) end
    function core:initPoisonousMushroom() self:setPoisonousMushroom('Base.MushroomGeneric'..(ZombRand(6)+1)) end
    Core.getGitRevisionString=core.getGitRevision
    core.getGitSha,core.getGitRevisionString=core.getGitRevision,core.getGitRevision
    Core.optionModsEnabled=true
    function core:getOptionModsEnabled() return Core.optionModsEnabled end
    function core:setOptionModsEnabled(value) Core.optionModsEnabled=value==true end
    local function flag(name,initial,setter)
        local value=initial
        core['is'..name]=function() return value end
        core[setter or 'set'..name]=function(self,b) value=b==true end
    end
    flag('ShowPing',true)
    flag('ForceSnow',false)
    flag('ZombieGroupSound',true)
    flag('SelectingAll',false,'setIsSelectingAll')
    flag('Azerty',false)
    flag('NoSave',false)
    flag('ShowFirstTimeVehicleTutorial',false)
    flag('ShowFirstTimeWeatherTutorial',false)
    flag('AnimPopupDone',false)
    flag('ModsPopupDone',false)
    flag('CollideZombies',true)
    flag('FlashIsoCursor',false)
    flag('DisplayPlayerModel',true)
    flag('DisplayCursor',true)
    local selectedMap,blinkingMoodle
    function core:getSelectedMap() return selectedMap end
    function core:setSelectedMap(value) selectedMap=value end
    function core:getBlinkingMoodle() return blinkingMoodle end
    function core:setBlinkingMoodle(value) blinkingMoodle=value end
    local consoleSize=5120
    function core:getConsoleDotTxtSizeKB() return consoleSize end
    function core:setConsoleDotTxtSizeKB(kb)
        if type(kb)=='string' then
            kb=PZMath.tryParseInt(kb,-1)
            if kb<=0 then return end
        end
        consoleSize=math.max(512,math.min(102400,(math.modf(kb))))
    end
    local function setMixer(name)
        local key='option'..name..'Volume'
        local opt=assert(fields[key])
        core['setOption'..name..'Volume']=function(self,value)
            opt:setValue(value)
            local manager=getSoundManager()
            manager['set'..name..'Volume'](manager,float(opt:getValue()/10))
        end
    end
    for _,name in ipairs({'Sound','Music','Ambient','VehicleEngine'}) do setMixer(name) end
    local function readFloat(suffix)
        local option=assert(fields['option'..suffix])
        core['getOption'..suffix]=function() return float(option:getValue()) end
    end
    for _,suffix in ipairs({'MinChatOpaque','MaxChatOpaque','ChatFadeTime','PrecipitationSpeedMultiplier'}) do
        readFloat(suffix)
    end
    local opacity={[0]=0,0.05,0.1,0.15,0.3,0.5,0.75}
    function core:getIsoCursorAlpha() return float(opacity[self:getIsoCursorVisibility()] or 0.05) end
    local ignoreDistance={-1,1.5,2,2.5,3}
    function core:getIgnoreProneZombieRange() return ignoreDistance[self:getOptionIgnoreProneZombieRange()] or -1 end
end
Core.width,Core.height=1280,720
function core:getScreenWidth() return Core.width end
function core:getScreenHeight() return Core.height end
function core:getOptionFontSizeReal()
    local size=self:getOptionFontSize()
    if size~=6 then return size end
    local level=math.floor((self:getScreenHeight()-1080)/132)+1
    return level<=0 and 1 or level==1 and 2 or level<=3 and 3 or level<=6 and 4 or 5
end
function core:getAutoZoom(i) return fields.autoZoom:getElement(i):getValue() end
function core:setAutoZoom(i,value) fields.autoZoom:getElement(i):setValue(value) end
function core:getOptionSingleContextMenu(i) return fields.optionSingleContextMenu:getElement(i):getValue() end
function core:setOptionSingleContextMenu(i,v) fields.optionSingleContextMenu:getElement(i):setValue(v) end
local function color(name,key)
    local option=fields[key]
    local v
    core['get'..name]=function()
        if not v then
            if name=='MpTextColor' then
                local function channel() return (120+ZombRand(135))/255 end
                v=ColorInfo.new(channel(),channel(),channel(),1)
                option:setValueVarArgs(v.r,v.g,v.b)
            else v=ColorInfo.new() end
        end
        return option:getValueAsColorInfo(v)
    end
    core['set'..name]=function(self,c)
        option:setValueVarArgs(c.r,c.g,c.b)
        if name=='MpTextColor' then v=c
        else v=v or ColorInfo.new() v:set(c.r,c.g,c.b,c.a) end
    end
end
color('MpTextColor','optionMpTextColor')
color('ObjectHighlitedColor','optionObjectHighlightColor')
color('WorldItemHighlightColor','optionWorldItemHighlightColor')
color('GoodHighlitedColor','optionGoodHighlightColor')
color('BadHighlitedColor','optionBadHighlightColor')
color('TargetColor','optionTargetColor')
color('NoTargetColor','optionNoTargetColor')
"#;
