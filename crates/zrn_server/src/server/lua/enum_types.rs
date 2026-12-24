//! Ordinal adapters for statically indexed production data. This is a closed
//! catalog, never a class loader. Exposure order and member order are independent.
use super::{ChunkMode,Lua,Table};
pub(super) fn install(lua:&Lua,api:&Table) -> mlua::Result<()> {
    let float=lua.create_function(|_,n:f32|Ok(n))?;
    lua.load(CONVERSIONS).set_mode(ChunkMode::Text).call::<()>((api,float))?;
    lua.load(TYPES).set_mode(ChunkMode::Text).call::<()>((api, MEMBERS, lua.globals(), LABELS))?;
    install_profile_flags(lua, api)?;
    install_body_part_queries(lua, api)
}

struct BodyPartView<'a> {
    projected: &'a Table,
    tokens: Vec<Table>,
}
impl BodyPartView<'_> {
    fn keep(&mut self, token: Table) -> usize {
        let index = self.tokens.len();
        self.tokens.push(token);
        index
    }
}
fn ragdoll_part_is_arm(projected: &Table, index: i32) -> mlua::Result<bool> {
    use mlua::ObjectLike;
    let mut view = BodyPartView { projected, tokens: Vec::new() };
    crate::native_methods::migrated_0551fb46e8380951ef1d(&mut view, index,
        |s| { let token = s.projected.raw_get::<Table>("BODYPART_LEFT_UPPER_ARM")?; Ok(Some(s.keep(token))) },
        |s, h| s.tokens[h.ok_or_else(super::bad)?].call_method::<i32>("ordinal", ()),
        |s| { let token = s.projected.raw_get::<Table>("BODYPART_RIGHT_LOWER_ARM")?; Ok(Some(s.keep(token))) },
    )
}
fn ragdoll_part_is_head(projected: &Table, index: i32) -> mlua::Result<bool> {
    use mlua::ObjectLike;
    let mut view = BodyPartView { projected, tokens: Vec::new() };
    crate::native_methods::migrated_4c1bb674b0a50afcefa8(&mut view, index,
        |s| { let token = s.projected.raw_get::<Table>("BODYPART_HEAD")?; Ok(Some(s.keep(token))) },
        |s, h| s.tokens[h.ok_or_else(super::bad)?].call_method::<i32>("ordinal", ()),
    )
}
fn ragdoll_part_is_leg(projected: &Table, index: i32) -> mlua::Result<bool> {
    use mlua::ObjectLike;
    let mut view = BodyPartView { projected, tokens: Vec::new() };
    crate::native_methods::migrated_4199abd4709d72023580(&mut view, index,
        |s| { let token = s.projected.raw_get::<Table>("BODYPART_LEFT_UPPER_LEG")?; Ok(Some(s.keep(token))) },
        |s, h| s.tokens[h.ok_or_else(super::bad)?].call_method::<i32>("ordinal", ()),
        |s| { let token = s.projected.raw_get::<Table>("BODYPART_RIGHT_LOWER_LEG")?; Ok(Some(s.keep(token))) },
    )
}
fn install_body_part_queries(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let parts: Table = api.raw_get::<mlua::Function>("enumClass")?.call("zombie.core.physics.RagdollBodyPart")?;
    {
        let receiver = parts.clone();
        parts.raw_set("isArm", lua.create_function(move |_, i: i32| ragdoll_part_is_arm(&receiver, i))?)?;
    }
    {
        let receiver = parts.clone();
        parts.raw_set("isHead", lua.create_function(move |_, i: i32| ragdoll_part_is_head(&receiver, i))?)?;
    }
    {
        let receiver = parts.clone();
        parts.raw_set("isLeg", lua.create_function(move |_, i: i32| ragdoll_part_is_leg(&receiver, i))?)?;
    }
    Ok(())
}


// Only the active owner's saved selections enter this projection. Its bitset
// and the Lua enum token map never feed back into permissions or simulation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileRef {
    Actor, Record, Set, Array, List, Names, Name, Token(u8),
}
const PROFILE_FLAGS: &[(&str, &str)] = &[
    ("GOD_MODE", "GodMod"),
    ("INVISIBLE", "Invisible"),
    ("UNLIMITED_ENDURANCE", "UnlimitedEndurance"),
    ("UNLIMITED_AMMO", "UnlimitedAmmo"),
    ("KNOW_ALL_RECIPES", "KnowAllRecipes"),
    ("UNLIMITED_CARRY", "UnlimitedCarry"),
    ("BUILD", "BuildCheat"),
    ("FARMING", "FarmingCheat"),
    ("FISHING", "FishingCheat"),
    ("HEALTH", "HealthCheat"),
    ("MECHANICS", "MechanicsCheat"),
    ("FAST_MOVE", "FastMove"),
    ("MOVABLES", "MoveableCheat"),
    ("TIMED_ACTION_INSTANT", "TimedActionInstant"),
    ("BRUSH_TOOL", "BrushTool"),
    ("NO_CLIP", "NoClip"),
    ("CAN_SEE_EVERYONE", "CanSeeAll"),
    ("CAN_HEAR_EVERYONE", "CanHearAll"),
    ("ZOMBIES_DONT_ATTACK", "ZombiesDontAttack"),
    ("LOOT_ZED", "LootZed"),
    ("LOOT_LOG", "LootLog"),
    ("DEBUG_CONTEXT_MENU", "DebugContextMenu"),
    ("ANIMAL", "AnimalCheat"),
    ("ANIMAL_EXTRA_VALUES", "AnimalExtraValues"),
    ("ALWAYS_DAY", "AlwaysDay"),
];
fn profile_error() -> mlua::Error {
    mlua::Error::RuntimeError("invalid character flag reference".into())
}
fn profile_ordinal(id: i8) -> mlua::Result<u8> {
    use ProfileRef::*;
    let token = crate::native_methods::migrated_30c593a9735d6e7d2a03(
        &mut (), id, |_| Ok(Some(Array)),
        |_, array, index| {
            if array!=Some(Array) || !(0..PROFILE_FLAGS.len() as i32).contains(&index) {
                return Err(profile_error());
            }
            Ok(Some(Token(index as u8)))
        },
    )?;
    match token { Some(Token(k)) => Ok(k), _ => Err(profile_error()) }
}
fn profile_name(name: Option<String>) -> mlua::Result<Option<u8>> {
    use ProfileRef::*;
    let key = name.as_ref().map(|_| Name);
    let token = crate::native_methods::migrated_2b982366dd474cf89760(
        &mut name.as_deref(), key, |_| Ok(Some(Names)),
        |name, map, k| {
            if map!=Some(Names) || k!=key { return Err(profile_error()); }
            Ok(PROFILE_FLAGS.iter().position(|&(s,_)| Some(s)==*name).map(|i| Token(i as u8)))
        },
        |_, val| match val { None | Some(Token(_)) => Ok(()), _ => Err(profile_error()) },
    )?;
    match token { Some(Token(k)) => Ok(Some(k)), None => Ok(None), _ => Err(profile_error()) }
}
fn profile_tooltip(index: u8) -> mlua::Result<&'static str> {
    let slot = PROFILE_FLAGS.get(index as usize).map(|_| index);
    let id = crate::native_methods::migrated_a1651044428cf0fa27a9(&slot).ok_or_else(profile_error)?;
    Ok(PROFILE_FLAGS[id as usize].1)
}
fn profile_list(list: Table) -> mlua::Result<Table> {
    let handle = crate::native_methods::migrated_ef319a05b52976aeadea(&mut (), |_| {
        Ok::<_,mlua::Error>(Some(ProfileRef::List))
    })?;
    if handle!=Some(ProfileRef::List) { return Err(profile_error()); }
    Ok(list)
}
fn profile_record(_: &mut u32, receiver: Option<ProfileRef>) -> mlua::Result<Option<ProfileRef>> {
    if receiver!=Some(ProfileRef::Actor) { return Err(profile_error()); }
    Ok(crate::native_methods::migrated_00091e6e70ec13ab22da(&Some(ProfileRef::Record)))
}
fn profile_storage(_: &mut u32, receiver: Option<ProfileRef>) -> mlua::Result<Option<ProfileRef>> {
    if receiver!=Some(ProfileRef::Record) { return Err(profile_error()); }
    Ok(Some(ProfileRef::Set))
}
fn profile_server(bits: &mut u32, receiver: Option<ProfileRef>) -> mlua::Result<bool> {
    if receiver!=Some(ProfileRef::Record) { return Err(profile_error()); }
    // Non-debug, non-client dedicated server.
    crate::native_methods::migrated_f54b8864783bc7302860(bits, |_| Ok(false), |_| Ok(false), |_| Ok(true))
}
fn profile_bit(container: Option<ProfileRef>, key: Option<ProfileRef>) -> mlua::Result<u32> {
    match (container, key) {
        (Some(ProfileRef::Set), Some(ProfileRef::Token(i))) if (i as usize) < PROFILE_FLAGS.len() => Ok(1u32 << i),
        _ => Err(profile_error()),
    }
}
// Private EnumSet.add is used only when restoring a saved flag.
fn profile_insert(bits: &mut u32, id: u8) -> mlua::Result<()> {
    let token = ProfileRef::Token(profile_ordinal(id as i8)?);
    crate::native_methods::migrated_0d843ef59343d439f05e(bits, ProfileRef::Record, Some(token), profile_storage,
        |bits, set, key| {
            let mask = profile_bit(set, key)?;
            let added = *bits & mask == 0;
            *bits |= mask;
            Ok(added)
        })
}
pub(super) fn selected_profile_flags(saved: &[u8]) -> Option<u32> {
    let mut bits = 0;
    for &id in saved {
        // Keep opaque saves intact. No partial selection is projected if a
        // modded member is outside the pinned enum.
        profile_insert(&mut bits, id).ok()?;
    }
    Some(bits)
}
fn profile_contains(bits: &mut u32, receiver: Option<ProfileRef>, key: Option<ProfileRef>) -> mlua::Result<bool> {
    crate::native_methods::migrated_f5d8f15d951a6a2f2f15(bits, receiver.ok_or_else(profile_error)?, key,
        profile_server, profile_storage,
        |bits, set, key| match key {
            None => Ok(false),
            Some(_) => Ok(*bits & profile_bit(set, key)? != 0),
        })
}
fn profile_query(bits: &mut u32, id: Option<u8>) -> mlua::Result<bool> {
    crate::native_methods::migrated_9a477bd33924bb64e00e(bits, ProfileRef::Actor, id.map(ProfileRef::Token),
        profile_record, profile_contains)
}
fn profile_god_mode(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_55db82f78623e43bf167(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(0))), profile_contains)
}
fn profile_invisible(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_280086f8ff52c7706ee2(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(1))), profile_contains)
}
fn profile_unlimited_endurance(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_61d9f1fdeca5f90110d8(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(2))), profile_contains)
}
fn profile_unlimited_ammo(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_53e55b44bddd00a34c1b(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(3))), profile_contains)
}
fn profile_know_all_recipes(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_72a0ad7d5408e9d5c265(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(4))), profile_contains)
}
fn profile_unlimited_carry(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_e98a51c30d18dd8fabb3(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(5))), profile_contains)
}
fn profile_build(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_b42b9bd343ae5794ea8f(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(6))), profile_contains)
}
fn profile_farming(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_16ed162e8ff1287ec5af(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(7))), profile_contains)
}
fn profile_fishing(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_655fd26a9be7bac80904(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(8))), profile_contains)
}
fn profile_health(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_0becb81e7e262eaa9bb9(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(9))), profile_contains)
}
fn profile_mechanics(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_8d9de4cdfcf12891fbd4(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(10))), profile_contains)
}
fn profile_fast_move(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_1758410edfd4bfb65e2b(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(11))), profile_contains)
}
fn profile_movables(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_784d0c929812bb862225(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(12))), profile_contains)
}
fn profile_timed_action_instant(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_d16baf271b8faafb4a08(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(13))), profile_contains)
}
fn profile_brush_tool(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_2a18ed5e27e340580cba(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(14))), profile_contains)
}
fn profile_no_clip(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_5383372a95dc8706dc3f(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(15))), profile_contains)
}
fn profile_can_see_everyone(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_0cf87b9c33e18d525d8f(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(16))), profile_contains)
}
fn profile_can_hear_everyone(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_36a892bb18533ddebce9(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(17))), profile_contains)
}
fn profile_zombies_dont_attack(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_5002e1f9dd9395ec05e5(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(18))), profile_contains)
}
fn profile_loot_zed(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_2248cad8c4caf83c341a(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(19))), profile_contains)
}
fn profile_loot_log(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_4921858c111903905b87(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(20))), profile_contains)
}
fn profile_debug_context_menu(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_9c64f7abae5e957ede31(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(21))), profile_contains)
}
fn profile_animal(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_9a8d2e02b534ca5689cf(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(22))), profile_contains)
}
fn profile_animal_extra_values(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_cf900738804d83565bd8(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(23))), profile_contains)
}
fn profile_always_day(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_b1e229ee66240c990da2(bits, ProfileRef::Actor, profile_record,
        |_| Ok(Some(ProfileRef::Token(24))), profile_contains)
}
fn profile_ghost(bits: &mut u32) -> mlua::Result<bool> {
    crate::native_methods::migrated_c2877973750859cae45b(bits, ProfileRef::Actor, |bits, actor| {
        if actor!=Some(ProfileRef::Actor) { return Err(profile_error()); }
        profile_invisible(bits)
    })
}
fn install_profile_flags(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let reads = lua.create_table()?;
    reads.raw_set("isGodMod", lua.create_function(|_, mut bits:u32| profile_god_mode(&mut bits))?)?;
    reads.raw_set("isInvisible", lua.create_function(|_, mut bits:u32| profile_invisible(&mut bits))?)?;
    reads.raw_set("isUnlimitedEndurance", lua.create_function(|_, mut bits:u32| profile_unlimited_endurance(&mut bits))?)?;
    reads.raw_set("isUnlimitedAmmo", lua.create_function(|_, mut bits:u32| profile_unlimited_ammo(&mut bits))?)?;
    reads.raw_set("isKnowAllRecipes", lua.create_function(|_, mut bits:u32| profile_know_all_recipes(&mut bits))?)?;
    reads.raw_set("isUnlimitedCarry", lua.create_function(|_, mut bits:u32| profile_unlimited_carry(&mut bits))?)?;
    reads.raw_set("isBuildCheat", lua.create_function(|_, mut bits:u32| profile_build(&mut bits))?)?;
    reads.raw_set("isFarmingCheat", lua.create_function(|_, mut bits:u32| profile_farming(&mut bits))?)?;
    reads.raw_set("isFishingCheat", lua.create_function(|_, mut bits:u32| profile_fishing(&mut bits))?)?;
    reads.raw_set("isHealthCheat", lua.create_function(|_, mut bits:u32| profile_health(&mut bits))?)?;
    reads.raw_set("isMechanicsCheat", lua.create_function(|_, mut bits:u32| profile_mechanics(&mut bits))?)?;
    reads.raw_set("isFastMoveCheat", lua.create_function(|_, mut bits:u32| profile_fast_move(&mut bits))?)?;
    reads.raw_set("isMovablesCheat", lua.create_function(|_, mut bits:u32| profile_movables(&mut bits))?)?;
    reads.raw_set("isTimedActionInstantCheat", lua.create_function(|_, mut bits:u32| profile_timed_action_instant(&mut bits))?)?;
    reads.raw_set("isCanUseBrushTool", lua.create_function(|_, mut bits:u32| profile_brush_tool(&mut bits))?)?;
    reads.raw_set("isNoClip", lua.create_function(|_, mut bits:u32| profile_no_clip(&mut bits))?)?;
    reads.raw_set("canSeeAll", lua.create_function(|_, mut bits:u32| profile_can_see_everyone(&mut bits))?)?;
    reads.raw_set("canHearAll", lua.create_function(|_, mut bits:u32| profile_can_hear_everyone(&mut bits))?)?;
    reads.raw_set("isZombiesDontAttack", lua.create_function(|_, mut bits:u32| profile_zombies_dont_attack(&mut bits))?)?;
    reads.raw_set("canUseLootZed", lua.create_function(|_, mut bits:u32| profile_loot_zed(&mut bits))?)?;
    reads.raw_set("canUseLootLog", lua.create_function(|_, mut bits:u32| profile_loot_log(&mut bits))?)?;
    reads.raw_set("canUseDebugContextMenu", lua.create_function(|_, mut bits:u32| profile_debug_context_menu(&mut bits))?)?;
    reads.raw_set("isAnimalCheat", lua.create_function(|_, mut bits:u32| profile_animal(&mut bits))?)?;
    reads.raw_set("isAnimalExtraValuesCheat", lua.create_function(|_, mut bits:u32| profile_animal_extra_values(&mut bits))?)?;
    reads.raw_set("isAlwaysDayCheat", lua.create_function(|_, mut bits:u32| profile_always_day(&mut bits))?)?;
    reads.raw_set("isGhostMode", lua.create_function(|_, mut bits: u32| profile_ghost(&mut bits))?)?;
    lua.load(PROFILE_VIEWS).set_mode(ChunkMode::Text).call::<()>((
        api, reads,
        lua.create_function(|_, (mut bits,id): (u32,Option<u8>)| profile_query(&mut bits,id))?,
        lua.create_function(|_, id:i8| profile_ordinal(id))?,
        lua.create_function(|_, name:Option<String>| profile_name(name))?,
        lua.create_function(|_, id:u8| profile_tooltip(id))?,
        lua.create_function(|_, list:Table| profile_list(list))?,
    ))
}
const PROFILE_VIEWS: &str = r#"
local api,reads,query,ordinal,byName,tooltip,asList=...
local assert,pairs=assert,pairs
local class=assert(api.enumClass('zombie.characters.CheatType'))
local values,ids=class.values(),{}
local list=asList(api.readOnlyList(values))
function class.getList() return list end
function class.fromId(id) return values[1+ordinal(id)] end
function class.fromString(name)
    local i=byName(name)
    if i~=nil then return values[1+i] end
end
for i,token in ipairs(values) do
    ids[token]=i-1
    function token:getTooltip() return tooltip(ids[self]) end
end
local selection=setmetatable({},{__mode='k'})
local records=setmetatable({},{__mode='k'})
local playerMethods={}
local function isSet(receiver,flag)
    return query(assert(selection[receiver],'unavailable character flags'),ids[flag])
end
function playerMethods:getCheats() return records[self] end
playerMethods.isCheatSet=isSet
for name,read in pairs(reads) do
    playerMethods[name]=function(self)
        return read((assert(selection[self],'unavailable character flags')))
    end
end
function api.bindAdmittedFlags(player,bits)
    local record=records[player]
    if bits==nil then
        if record then
            selection[record],selection[player],records[player]=nil,nil,nil
            for name,fn in pairs(playerMethods) do
                if player[name]==fn then player[name]=nil end
            end
        end
        return
    end
    if not record then
        record={isSet=isSet}
        records[player]=record
    end
    selection[player],selection[record]=bits,bits
    for name,fn in pairs(playerMethods) do player[name]=fn end
end
"#;
// Generated by tools/enum_conversions.py from the paired ordinal and payload records.
const CONVERSIONS:&str=r#"
local api,float=...
local function convert(name,rows,decorate)
    local class=assert(api.enumClass(name),'missing enum')
    local values=class.values()
    assert(#values==#rows,'enum size mismatch')
    for i,row in ipairs(rows) do
        local token=values[i]
        assert(token==class[row[1]],'enum order mismatch')
        decorate(token,row[2],row[3])
    end
    return class
end
local function network(name,rows)
    local lookup={}
    local class=convert(name,rows,function(token,text)
        local folded=text:lower()
        lookup[folded]=lookup[folded] or token
        function token:toString() return text end
        if name=='zombie.network.NetworkVariables$ZombieState' then
            function token:toByte() return self:ordinal() end
        end
    end)
    local fallback=class[rows[1][1]]
    function class.fromString(value) return value and lookup[value:lower()] or fallback end
    NetworkVariables[class.getSimpleName()]=class
end
local function frequency(name,rows)
    local codes={}
    local class=convert(name,rows,function(token,value,chance)
        codes[value]=codes[value] or token
        function token:getLockChance() return chance end
    end)
    function class.fromValue(value) return codes[value] or class.VeryOften end
end
local function gender(name,rows)
    local labels={}
    local class=convert(name,rows,function(token,label,key)
        labels[label:lower()]=token
        function token:getGenderStr() return label end
        function token:getDisplayStringKey() return key end
        function token:getDisplayString() return getText(self:getDisplayStringKey()) end
        function token:toString() return self:getGenderStr() end
    end)
    function class.fromString(value)
        if type(value)=='string' then return labels[value:lower()] end
    end
end
local function alignment(name,rows)
    convert(name,rows,function(token,x,y)
        function token:getXmod() return x end
        function token:getYmod() return y end
        function token:getX(vector)
            if vector:isxPercent() then return vector:getX() end
            return float(vector:getX()-float(vector:getW()*x))
        end
        function token:getY(vector)
            if vector:isyPercent() then return vector:getY() end
            return float(vector:getY()-float(vector:getH()*y))
        end
    end)
end
function api.installEnumConversions()
    NetworkVariables=NetworkVariables or {}
    network('zombie.network.NetworkVariables$ThumpType',{
        {'TTNone',""},
        {'TTDoor',"Door"},
        {'TTClaw',"DoorClaw"},
        {'TTBang',"DoorBang"},
    })
    network('zombie.network.NetworkVariables$WalkType',{
        {'WT1',"1"},
        {'WT2',"2"},
        {'WT3',"3"},
        {'WT4',"4"},
        {'WT5',"5"},
        {'WTSprint1',"sprint1"},
        {'WTSprint2',"sprint2"},
        {'WTSprint3',"sprint3"},
        {'WTSprint4',"sprint4"},
        {'WTSprint5',"sprint5"},
        {'WTSlow1',"slow1"},
        {'WTSlow2',"slow2"},
        {'WTSlow3',"slow3"},
    })
    network('zombie.network.NetworkVariables$ZombieState',{
        {'Idle',"idle"},
        {'WalkToward',"walktoward"},
        {'TurnAlerted',"turnalerted"},
        {'PathFind',"pathfind"},
        {'Sitting',"sitting"},
        {'HitReaction',"hitreaction"},
        {'HitReactionHit',"hitreaction-hit"},
        {'Thump',"thump"},
        {'ClimbFence',"climbfence"},
        {'Lunge',"lunge"},
        {'Attack',"attack"},
        {'AttackNetwork',"attack-network"},
        {'AttackVehicle',"attackvehicle"},
        {'AttackVehicleNetwork',"attackvehicle-network"},
        {'Bumped',"bumped"},
        {'ClimbWindow',"climbwindow"},
        {'EatBody',"eatbody"},
        {'FaceTarget',"face-target"},
        {'FakeDead',"fakedead"},
        {'FakeDeadAttack',"fakedead-attack"},
        {'FakeDeadAttackNetwork',"fakedead-attack-network"},
        {'FallDown',"falldown"},
        {'Falling',"falling"},
        {'GetDown',"getdown"},
        {'Getup',"getup"},
        {'Grappled',"grappled"},
        {'HitWhileStaggered',"hitwhilestaggered"},
        {'LungeNetwork',"lunge-network"},
        {'OnGround',"onground"},
        {'StaggerBack',"staggerback"},
        {'WalkTowardNetwork',"walktoward-network"},
        {'AnimalAlerted',"alerted"},
        {'AnimalDeath',"death"},
        {'AnimalEating',"eating"},
        {'AnimalHutch',"hutch"},
        {'AnimalTrailer',"trailer"},
        {'AnimalWalk',"walk"},
        {'AnimalZone',"zone"},
        {'FakeZombieStay',"fakezombie-stay"},
        {'FakeZombieNormal',"fakezombie-normal"},
        {'FakeZombieAttack',"fakezombie-attack"},
    })
    gender('zombie.characters.CharacterGender',{
        {'MALE',"Male","IGUI_char_Male"},
        {'FEMALE',"Female","IGUI_char_Female"},
    })
    frequency('zombie.iso.objects.IsoWindow$LockedHouseFrequency',{
        {'Never',0,0},
        {'ExtremelyRare',1,5},
        {'Rare',2,10},
        {'Sometimes',3,50},
        {'Often',4,60},
        {'VeryOften',5,70},
    })
    alignment('zombie.scripting.ui.VectorPosAlign',{
        {'None',0.0,0.0},
        {'TopLeft',0.0,0.0},
        {'TopMiddle',0.5,0.5},
        {'TopRight',1.0,1.0},
        {'CenterLeft',0.0,0.5},
        {'CenterMiddle',0.5,0.5},
        {'CenterRight',1.0,0.5},
        {'BottomLeft',0.0,1.0},
        {'BottomMiddle',0.5,1.0},
        {'BottomRight',1.0,1.0},
    })
end
"#;
const TYPES:&str=r#"
local api,records,env,payloads=...
local identifiers={}
for key,accessor,fields in payloads:gmatch('([%w_.$]+)|(%w+)|([^\r\n]+)') do
    local list={accessor=accessor}
    for field in fields:gmatch('[^|]+') do list[#list+1]=field end
    identifiers[key]=list
end
local symbols,classes,byId,ids,owners,declared={},{},{},{},{},{}
local function simple(k) return k:match('[^.$]+$') end
local function setExposed(key,id)
    byId[id],ids[key]=key,id
end
for path,index,words in records:gmatch('([%w_.$]+) ([%d,%-]+) ([%w_ ]+)') do
    symbols[path]=words
    for id in index:gmatch('%d+') do setExposed(path,tonumber(id)) end
end
local arrays={__metatable=false,__index={
    get=function(a,i) return a[i+1] end,
    size=function(a) return #a end,
    isEmpty=function(a) return #a==0 end
}}
local function resolve(path)
    if classes[path] then return classes[path] end
    local words=symbols[path]
    if not words then return nil end
    local short=simple(path)
    -- Character creation already retains the two gender tokens. Keep
    -- their identity when a stream resolves the class by full name.
    local existing=(ids[path] or path=='zombie.characters.CharacterGender') and rawget(env,short)
    local order,syms,members,labels,positions={},{},{},{},{}
    local share=type(existing)=='table' and type(rawget(existing,'values'))=='function'
    for k in words:gmatch('%S+') do
        order[#order+1]=k
        if share and type(rawget(existing,k))~='table' then share=false end
    end
    local catalog=share and existing or {}
    local methods={}
    function methods:getClass() return catalog end
    methods.getDeclaringClass=methods.getClass
    function methods:name() return labels[self] end
    function methods:ordinal() return positions[self] end
    if path=='zombie.network.PacketTypes$PacketType' then
        methods.getId=methods.ordinal
        function catalog.getById(id)
            if type(id)=='number' and id>=0 and id<#members then return members[id+1] end
        end
    end
    function methods:toString() return labels[self] end
    local data=identifiers[path]
    if data then
        assert(#order==#data,'script identifier count mismatch')
        methods[data.accessor]=function(self) return data[positions[self]+1] end
    end
    function methods:equals(other) return self==other end
    function methods:compareTo(other)
        assert(positions[other]~=nil,'different enum types')
        return positions[self]-positions[other]
    end
    local mt={__index=methods,__metatable=false,__tostring=methods.toString}
    if path:find('zombie.network.NetworkVariables$',1,true)==1 then
        mt.__tostring=function(value) return value:toString() end
    end
    for i,symbol in ipairs(order) do
        local value=share and rawget(existing,symbol) or setmetatable({},mt)
        members[i],syms[symbol]=value,value
        positions[value],labels[value],owners[value]=i-1,symbol,path
        if share and data then value[data.accessor]=methods[data.accessor] end
        if not share then catalog[symbol]=value end
    end
    local function values()
        local out={}
        for n,v in ipairs(members) do out[n]=v end
        return setmetatable(out,arrays)
    end
    if not share then
        function catalog.valueOf(symbol)
            local v=syms[symbol]
            assert(v,'unknown enum member')
            return v
        end
        catalog.values=values
    elseif not rawget(catalog,'valueOf') then
        catalog.valueOf=function(k) local v=syms[k] assert(v,'unknown enum member') return v end
    end
    if not rawget(catalog,'getSimpleName') then catalog.getSimpleName=function() return short end end
    if not rawget(catalog,'getName') then catalog.getName=function() return path end end
    if not rawget(catalog,'getEnumConstants') then catalog.getEnumConstants=values end
    if not rawget(catalog,'isEnum') then catalog.isEnum=function() return true end end
    classes[path],declared[catalog]=catalog,path
    if ids[path] and existing==nil then rawset(env,short,catalog) end
    return catalog
end
api.enumClass=resolve
function api.getExposedEnumClassFromId(id)
    if byId[id] then return resolve(byId[id]) end
end
function api.getExposedEnumClassId(catalog) return ids[declared[catalog]] end
function api.isExposedEnum(catalog) return api.getExposedEnumClassId(catalog)~=nil end
function api.visitExposedEnums(visitor)
    for id,path in pairs(byId) do visitor(api.getExposedEnumClassFromId(id),simple(path)) end
end
for id,path in pairs(byId) do api.getExposedEnumClassFromId(id) end
api.installControllerBindings()
api.installVehicleGears()
local function recognize(value)
    local path=owners[value]
    if path then return simple(path) end
    if type(value)=='table' then
        if declared[value] then return 'Class' end
        if type(value.getClass)=='function' then
            local class=value:getClass()
            if declared[class] then return simple(declared[class]) end
            if type(class)=='table' and type(class.getSimpleName)=='function' then return class:getSimpleName() end
        end
        if type(value.getFullType)=='function' and type(value.getID)=='function' then
            if type(value.getSaveType)=='function' then
                local save=value:getSaveType()
                if type(save)=='table' and type(save.name)=='function' then return save:name() end
            end
            return 'InventoryItem'
        end
        if type(value.getGameEntityType)=='function' then
            local tag=value:getGameEntityType()
            if owners[tag] then return tag:name() end
        end
        return 'KahluaTableImpl'
    end
    return ({string='String',number='Double',boolean='Boolean',['function']='LuaClosure'})[type(value)]
end
getClassSimpleName=recognize
-- The non-debug server never exposes a reflection handle or an invocation path.
local function rejectReflection() error('Not in debug',2) end
getNumClassFunctions,getClassFunction=rejectReflection,rejectReflection
getNumClassFields,getClassField,getClassFieldVal=rejectReflection,rejectReflection,rejectReflection
"#;
// Generated by tools/enum_labels.py. name() always keeps the symbol.
const LABELS:&str=r#"
zombie.scripting.objects.AnimalFeedType|toString|AnimalFeed|Grass|Nuts|Seeds
zombie.scripting.objects.CullFace|toString|Back|Front|None
zombie.scripting.objects.CustomContextMenu|toString|Chew|Drink|Eat|Smoke|Sniff|Take
zombie.scripting.objects.DigType|toString|Hoe|PickAxe|Shovel|Trowel
zombie.scripting.objects.EatType|toString|BleachBottle|Bottle|Bourbon|Bucket|Candrink|Cigarettes|EatBox|EatOffStick|EatSmall|GlugFood|2handbowl|2handforced|Pipe|Pizza|Plate|Popcan|Pot|Saucepan|Sniff|Teacup
zombie.scripting.objects.EntityCategory|toString|Barricades|Blacksmithing|Carpentry|Debug|Farming|Furniture|Masonry|Miscellaneous|Outdoors|Pottery|Welding|Wall Coverings
zombie.scripting.objects.FaceType|toString|N|E|S|W|SINGLE|W_OPEN|N_OPEN
zombie.scripting.objects.FoodType|toString|Bacon|Bean|Beef|Berry|Bread|Candy|CatFood|Cheese|Chocolate|Citrus|Cocoa|Coffee|DogFood|Dressing|Egg|Fish|Fruits|Game|Greens|Herb|HotPepper|Insect|Juice|Meat|Milk|Mushroom|NoExplicit|Nut|Oil|Pasta|Poultry|Rice|Roe|Sausage|Seafood|Seed|Stock|Sugar|Tea|Thickener|Vegetable|Vegetables|Venison
zombie.scripting.objects.ItemFabricType|toString|Cotton|Denim|Leather
zombie.scripting.objects.ModelAttachmentId|getId|world|head|head_hat|bowtie|Bip01_Prop2|Bip01_Prop1|knife_shoulder|muzzle
zombie.scripting.objects.PourType|toString|bowl|Bucket|Kettle|Mug|Pot|saucepan|wateringcan
zombie.scripting.objects.ReadType|toString|book|newspaper|photo
zombie.scripting.objects.SoundCategory|toString|Animals|AUTO|General|Item|Meta|Music|Object|Player|UI|Vehicle|World|Zombie
zombie.scripting.objects.SoundMasters|toString|Ambient|Music|VehicleEngine
zombie.scripting.objects.VehicleArea|toString|AnimalEntry|Engine|GasTank|LeftSiren|RightSiren|SeatFrontLeft|SeatFrontRight|SeatMiddleLeft|SeatMiddleRight|SeatRearLeft|SeatRearRight|TireFrontLeft|TireFrontRight|TireRearLeft|TireRearRight|TrailerAnimalFood|TruckBed
zombie.scripting.objects.VehicleAttachment|toString|trailer|trailerfront
zombie.scripting.objects.VehicleCategory|toString|bodywork|brakes|door|engine|gastank|lights|nodisplay|seat|suspension|tire
zombie.scripting.objects.VehicleEngineRpmType|toString|firebird|van
zombie.scripting.objects.VehicleItemEquip|toString|primary|secondary
zombie.scripting.objects.VehicleMechanicArea|toString|Back|Engine|Interior|Left|Right|Under
zombie.scripting.objects.VehiclePart|toString|Battery|Brake|BrakeFrontLeft|BrakeFrontRight|BrakeRearLeft|BrakeRearRight|Door|DoorFrontLeft|DoorFrontRight|DoorMiddleLeft|DoorMiddleRight|DoorRear|DoorRearLeft|DoorRearRight|Engine|EngineDoor|GasTank|GloveBox|Headlight|HeadlightLeft|HeadlightRearLeft|HeadlightRearRight|HeadlightRight|Heater|HoodOrnament|lightbar|Muffler|PassengerCompartment|Radio|Seat|SeatFrontLeft|SeatFrontRight|SeatMiddleLeft|SeatMiddleRight|SeatRear|SeatRearLeft|SeatRearRight|Suspension|SuspensionFrontLeft|SuspensionFrontRight|SuspensionRearLeft|SuspensionRearRight|TestPart1|Tire|TireFrontLeft|TireFrontRight|TireRearLeft|TireRearRight|TrailerAnimalEggs|TrailerAnimalFood|TrailerTrunk|TruckBed|TruckBedOpen|TrunkDoor|TrunkDoorOpened|Window|WindowFrontLeft|WindowFrontRight|WindowMiddleLeft|WindowMiddleRight|WindowRearLeft|WindowRearRight|Windshield|WindshieldRear
zombie.scripting.objects.VehiclePassenger|toString|*|FrontLeft|FrontRight|MiddleLeft|MiddleRight|RearLeft|RearRight
zombie.scripting.objects.VehiclePosition|toString|outside|inside|outside2
zombie.scripting.objects.VehicleSwitchSeat|toString|FrontLeft|FrontRight|MiddleLeft|MiddleRight|RearLeft|RearRight
zombie.scripting.objects.VehicleTable|toString|headlight|install|uninstall
zombie.scripting.objects.VehicleWheel|toString|RearLeft|RearRight|FrontRight|FrontLeft
"#;
const MEMBERS:&str=r#"
zombie.SlowMotionMultiplier - ONE HALF QUARTER EIGHTH SIXTEENTH THIRTYTWOTH SIXTYFORTH
zombie.UpdateSchedulerSimulationLevel - SIXTEENTH EIGHTH QUARTER HALF FULL
zombie.ai.State$Stage - Enter Execute Exit
zombie.ai.astar.AStarPathFinder$PathFindProgress - notrunning failed found notyetfound
zombie.ai.states.ClimbState$ClimbStatus - UNDEFINED BLOCKED OPEN_WINDOW WINDOW_FRAME FENCE LADDER_IDLE LADDER_OFF_TOP
zombie.ai.states.ClimbState$LadderDirection - UP DOWN IDLE
zombie.ai.states.ForceOpenState$ForcingType 0 DOOR_LEFT DOOR_RIGHT GARAGE_DOOR WINDOW
zombie.asset.Asset$State - EMPTY READY FAILURE
zombie.audio.GameSound$MasterVolume - Primary Ambient Music VehicleEngine
zombie.audio.ObjectAmbientEmitters$PowerPolicy - NotRequired InteriorHydro ExteriorOK StreetLight
zombie.audio.parameters.ParameterBroadcastGenre$BroadcastGenre - Generic News EntertainmentNews Drama KidsShow Sports MilitaryRadio AmateurRadio Commercial MusicDJ GenericVoices FranticMilitary
zombie.audio.parameters.ParameterBroadcastVoiceType$BroadcastVoiceType - Male Female
zombie.audio.parameters.ParameterCharacterMovementSpeed$MovementType - SneakWalk SneakRun Strafe Walk Run Sprint
zombie.audio.parameters.ParameterCurrentZone$Zone - None DeepForest Farm Forest Nav Town TrailerPark Vegetation
zombie.audio.parameters.ParameterDragMaterial$DragMaterial - Upstairs BrokenGlass Concrete Grass Gravel Puddle Snow Wood Carpet Dirt Sand Ceramic Metal
zombie.audio.parameters.ParameterEquippedBaggageContainer$ContainerType - None HikingBag DuffleBag PlasticBag SchoolBag ToteBag GarbageBag
zombie.audio.parameters.ParameterFenceTypeHigh$FenceType - WOOD METAL METAL_GATE
zombie.audio.parameters.ParameterFenceTypeLow$FenceType - WOOD METAL SANDBAG GRAVELBAG BARBWIRE ROADBLOCK METAL_GATE
zombie.audio.parameters.ParameterFootstepMaterial$FootstepMaterial - Upstairs BrokenGlass Concrete Grass Gravel Puddle Snow Wood Carpet Dirt Sand Ceramic Metal
zombie.audio.parameters.ParameterFootstepMaterial2$FootstepMaterial2 - None BrokenGlass PuddleShallow PuddleDeep Garbage Leaves
zombie.audio.parameters.ParameterMeleeHitSurface$Material - Default Body Fabric Glass Head Metal Plastic Stone Wood GarageDoor MetalDoor MetalGate PrisonMetalDoor SlidingGlassDoor WoodDoor WoodGate Tree
zombie.audio.parameters.ParameterMusicActionStyle$State - Official Legacy
zombie.audio.parameters.ParameterMusicIntensity$Intensity - Low Medium High
zombie.audio.parameters.ParameterMusicLibrary$Library - Official EarlyAccess Random
zombie.audio.parameters.ParameterMusicState$State - MainMenu Loading InGame PauseMenu Tutorial
zombie.audio.parameters.ParameterMusicThreat$ThreatLevel - Low Medium High
zombie.audio.parameters.ParameterMusicWakeState$State - Awake Sleeping WakeNormal WakeNightmare WakeZombies
zombie.audio.parameters.ParameterOverlapFoliageType$FoliageType - None Bush
zombie.audio.parameters.ParameterRoomType$RoomType - Generic Barn Mall Warehouse Prison Church Office Factory MovieTheater Basement Bunker House Commercial
zombie.audio.parameters.ParameterRoomTypeEx$RoomType - Generic AbandonedGrainmill Airport AirstripOffice AnimalsanctuaryKennels AnimalsanctuaryMain AnimalShelter ApartmentBuilding Arena01Derby Arena02Stables Arena04Publicbathroom Arena07Offices Arena08Changerooms Arena10Broadcasting Arena12Baseball Arena13Indoors Bakery Bank BarWood BarStone Bargnclothes Barn BasementApartmnetBuilding BasementBank BasementBar BasementDestroyedBuilding BasementChurch BasementColdwarBunker BasementConstruction01Factory BasementDetentionCentre BasementFactoryAbandoned BasementFirestation BasementGas BasementGeneralstore BasementGovernmentSecret BasementGunclub BasementHouse BasementHouseEastereggSpiffo BasementIndustrialMedium BasementOffices BasementPaddlewheeler BasementPlaza BasementPolice BasementRestaurant BasementSchool BasementStorefront Bedandbreakfast Boatclub Boathouse Bookstore Bowlingalley Brewery BrownbrickTownhouse BuildingDestroyed Busshelter Cabin CabinAbandoned Cardealership Carsupplystore Cattleauction Cattlelot Changerooms Church ChurchAbandoned ChurchBurnt CivilianMedia CivilianTent Cleaningservices Clothesstore Coffeeshop CaldwarBunker CommunityCentre ConvenienceStoreBurnt ConventionHall Cornerstore Countryclub CountryclubGolfcarts CountryclubMaintenance CountryclubMechanic CountryclubClubhouse CountryclubChangerooms CountryclubSauna CountryclubSnackbar CountryclubGuardbooth Departmentstore Depository Detentioncenter Diner Distillery Dock Emptystore Factory FarmStorage Farmhouse Farmhousing Farmstore Firestation Fishbait Fitnesscenter Freight Funeralhome Furniturestore Gallery GarageBurnt Garage Garagestorage Gardenstore Gas GasBurnt Gatehouse Generalstore Government Greenhouse Grocery Groundskeeper Guardbooth Gunclub Gym Hairdresser Hanger Hayshipping HighriseMgCenter HorseridingCentre Hospital Hotel HouseAbandoned HouseBurnt HouseCountry HouseDestroyed HouseGarage HouseGarageDamaged HouseLake HouseLarge HouseMedium HouseMediumDamaged HouseSmall HouseSmallDamaged HouseSuburb HouseSuburbGarage HouseTrapper IndustrialWarehouse IndustryDorm Kicthenshowroom Lakehouse Lasertag Laundromat LaundromatBurnt Library LibraryBurnt Liquorstore Lofts Mall Mansion Mausoleum Mechanic Medical MilitaryApartments MilitaryBorder MilitaryCommunications MilitaryHouse MilitaryTent MilitaryTower MilitaryTownhouse MilitaryTrailer Motel MotelDestroyed Movierental MusicfestivalTower MusicfestivalTrailer Musicstore Nursinghome Offices Officesupplies Optometrist Outhouse Paddlewheeler Paintshop ParkTreehouse ParkRestrooms ParkPlayhouse Pawnshop Paybooth Pharmacy Photobooth Pizzawhirled PizaawhirledBurnt Plaza PlazaBurnt Police PoliceBurnt Portacabin Post Prison PrisonGuardbooth PrisonGuardtower Publicwashroom RadioTowerHouse RadioTowerStation Radiostation Rangerstation Reccenter Recordingstudio RedbrickTownhouse Refinery Resort ResortCabin RestareaBathrooms Restaurant Rollerrink Sanatorium School SchoolColege SchoolDorms ScrapyardGarage Security Shack Shed Shelter Shootingrange ShopCamping ShopHunting Singleapartment Slaughterhouse Spa Speedway Sportstore Stables StoreAbandoned Storefront Summercamp Taxi TaxiGarage Theatre Thermalpowerstation Tobaccostore Tollbooth Toolstore Tornadoshelter Townhouse Trailer TrailerBurnt TrailerNice TrailerOffice Traincar Trainstation TrainstationAbadoned Trainyard TrainyardOffice Transportcompany Treehouse Truck Tvstudio Vetrenarian WadsworthBasemenet Warehousestorage WaterpurificationCheckpoint WaterpurificationMainBuilding WaterpurificationOffice Weddingstore Weldingshop Westpointcaboose Wildwestoffice WoodCabin WreckingyardOffice Zippee Victorian
zombie.audio.parameters.ParameterShoeType$ShoeType - Barefoot Boots FlipFlops Shoes Slippers Sneakers
zombie.audio.parameters.ParameterSinkType$SinkType - GENERIC CERAMIC METAL
zombie.audio.parameters.ParameterTripObstacleType$ObstacleType - WOOD METAL SANDBAG GRAVELBAG BARBWIRE TREE ZOMBIE COLLIDE_WITH_WALL METAL_BARS WINDOW
zombie.audio.parameters.ParameterVehicleHitLocation$HitLocation - Front Rear Side
zombie.audio.parameters.ParameterVehicleRoadMaterial$Material - Concrete Grass Gravel Puddle Snow Wood Carpet Dirt Sand Railroad
zombie.audio.parameters.ParameterWeatherEvent$Event - None FreshSnow
zombie.audio.parameters.ParameterZombieState$State - Idle Eating SearchTarget LockTarget AttackScratch AttackLacerate AttackBite Hit Death Reanimate Pushed GettingUp Attack RunOver
zombie.characterTextures.BloodBodyPartType 10 Hand_L Hand_R ForeArm_L ForeArm_R UpperArm_L UpperArm_R Torso_Upper Torso_Lower Head Neck Groin UpperLeg_L UpperLeg_R LowerLeg_L LowerLeg_R Foot_L Foot_R Back MAX
zombie.characterTextures.BloodClothingType 66 Apron ShirtNoSleeves JumperNoSleeves Shirt ShirtLongSleeves Jumper Jacket LongJacket ShortsShort Trousers Shoes FullHelmet Bag Hands Head Neck Groin UpperBody LowerBody LowerLegs UpperLegs LowerArms UpperArms Hand_L Hand_R ForeArm_L ForeArm_R UpperArm_L UpperArm_R UpperLeg_L UpperLeg_R LowerLeg_L LowerLeg_R Foot_L Foot_R
zombie.characters.BodyDamage.BodyPartType 1 Hand_L Hand_R ForeArm_L ForeArm_R UpperArm_L UpperArm_R Torso_Upper Torso_Lower Head Neck Groin UpperLeg_L UpperLeg_R LowerLeg_L LowerLeg_R Foot_L Foot_R MAX
zombie.characters.BodyDamage.Metabolics 2 Sleeping SeatedResting StandingAtRest SedentaryActivity Default DrivingCar LightDomestic HeavyDomestic DefaultExercise UsingTools LightWork MediumWork DiggingSpade HeavyWork ForestryAxe Walking2kmh Walking5kmh Running10kmh Running15kmh JumpFence ClimbRope Fitness FitnessHeavy MAX
zombie.characters.BodyDamage.Thermoregulator$Multiplier - Default MetabolicRateInc MetabolicRateDec BodyHeat CoreHeatExpand CoreHeatContract SkinCelcius SkinCelciusContract SkinCelciusExpand PrimaryDelta SecondaryDelta
zombie.characters.BodyDamage.Thermoregulator_tryouts$Multiplier - Default MetabolicRateInc MetabolicRateDec BodyHeat CoreHeatExpand CoreHeatContract SkinCelcius SkinCelciusContract SkinCelciusExpand PrimaryDelta SecondaryDelta
zombie.characters.Capability 63 None LoginOnServer PriorityLogin CantBeKickedIfTooLaggy ToggleGodModHimself ToggleInvisibleHimself ToggleInvincibleHimself ToggleNoclipHimself SeePlayersConnected TeleportToPlayer TeleportToCoordinates SeePublicServerOptions CanOpenLockedDoors CanGoInsideSafehouses CanAlwaysJoinServer SeesInvisiblePlayers CanSeeMessageForAdmin PVPLogTool CanSeePlayersStats CantBeKickedByAnticheat CantBeKickedByUser CantBeBannedByAnticheat CantBeBannedByUser SeeWorldMap CanMedicalCheat UIManagerProcessCommands UseDebugContextMenu ToggleGodModEveryone ToggleInvisibleEveryone ToggleNoclipEveryone TeleportPlayerToAnotherPlayer MakeEventsAlarmGunshot StartStopRain AddItem AddXP SeeNetworkUsers UseLootZed UseLootLog CreateHorde CreateStory KickUser DisplayServerMessage CanModifyPlayerStatsInThePlayerStatsUI CanModifyBodyStats AdminChat HideFromSteamUserList ToggleWriteRoleNameAbove BanUnbanUser EditMapSymbols ManipulateWhitelist ChangeAccessLevel CanSetupSafehouses CanSetupNonPVPZone FactionCheat AnswerTickets RolesRead ToggleUnlimitedEndurance ToggleKnowAllRecipes ToggleUnlimitedAmmo ToggleUnlimitedCarry UseMovablesCheat UseFastMoveCheat UseBuildCheat UseFarmingCheat UseFishingCheat UseHealthCheat UseMechanicsCheat UseTimedActionInstantCheat UseZombieDontAttackCheat GeneralCheats ModifyNetworkUsers EditItem GetSteamScoreboard GetStatistic SandboxOptions ReadUserLog AddUserlog WorkWithUserlog ClimateManager InspectPlayerInventory AnimalCheats DebugConsole PopmanManage ManipulateVehicle ManipulateMods ManipulateZombie CanSeeAll CanHearAll UseBrushToolManager IgnoreChatSlowMode EmptyLinesInChat SaveWorld QuitWorld ChangeAndReloadServerOptions ReloadLuaFiles BypassLuaChecksum RolesWrite ConnectWithDebug
zombie.characters.CharacterActionAnims 9 None Drink Read Chop_tree Disassemble Paint Eat Reload Dig DigShovel DigHoe DigPickAxe DigTrowel Pour Build BuildLow Craft Bandage TakePills Destroy Shave InsertBullets RemoveBullets
zombie.characters.CharacterGender - MALE FEMALE
zombie.characters.CharacterInputKeyBinding - Forward Backward Left Right Aim Melee Attack Run Interact WalkTo Crouch ReloadWeapon RackFirearm Sprint CancelAction ManualFloorAtk ZoomIn ZoomOut
zombie.characters.CharacterInputMode - NONE KEYBOARD GAMEPAD
zombie.characters.CharacterJoypadAxis2dBinding 8 Movement Aiming
zombie.characters.CharacterJoypadButtonBinding 7 Aim PrecisionAim Melee Attack Run Interact WalkTo Crouch ReloadWeapon RackFirearm Sprint CancelAction ManualFloorAtk Inventory Loot ClosePanel CycleLoot CycleInventory CycleTabsLeft CycleTabsRight TransferItem InteractOptions ClimbThrough SmashWindow Brakes CruiseControl ZoomIn ZoomOut
zombie.characters.CharacterSoundEmitter$footstep - upstairs grass wood concrete gravel snow
zombie.characters.CheatType 64 GOD_MODE INVISIBLE UNLIMITED_ENDURANCE UNLIMITED_AMMO KNOW_ALL_RECIPES UNLIMITED_CARRY BUILD FARMING FISHING HEALTH MECHANICS FAST_MOVE MOVABLES TIMED_ACTION_INSTANT BRUSH_TOOL NO_CLIP CAN_SEE_EVERYONE CAN_HEAR_EVERYONE ZOMBIES_DONT_ATTACK LOOT_ZED LOOT_LOG DEBUG_CONTEXT_MENU ANIMAL ANIMAL_EXTRA_VALUES ALWAYS_DAY
zombie.characters.ContextualAction$Action - NONE AnimalInteraction ClimbOverFence ClimbOverWall ClimbSheetRope ClimbThroughWindow OpenButcherHook OpenHutch RestOnFurniture ThrowGrappledTargetOutWindow ThrowGrappledOverFence ThrowGrappledIntoContainer ToggleCurtain ToggleDoor ToggleWindow ClimbLadderDown ClimbLadder
zombie.characters.DamageModifier - NONE LOW STANDARD HIGH EXTREME
zombie.characters.FallSeverity - None Light Hard Severe Lethal
zombie.characters.FallingWhileInjured - Head Leg Foot Arm Hand Spine
zombie.characters.HitDirEnum - FRONT BEHIND LEFT RIGHT
zombie.characters.InjurySeverity - LOW NORMAL HIGH
zombie.characters.IsoGameCharacter$BodyLocation - Head Leg Arm Chest Stomach Foot Hand
zombie.characters.IsoZombie$ZombieSound - Burned DeadCloseKilled DeadNotCloseKilled Hurt Idle Lunge MAX
zombie.characters.Moodles.Moodle$MoodleLevel - MinMoodleLevel LowMoodleLevel ModerateMoodleLevel HighMoodleLevel MaxMoodleLevel
zombie.characters.NetworkCharacter$Operation - INTERPOLATION EXTRAPOLATION NONE
zombie.characters.NetworkPlayerVariables$Flags - isSneaking isOnFire isAsleep isRunning isSprinting isCharging isChargingLT isDoShove hasDeferredMovement isOnFloor isCheatMode isDebugMode isDoGrapple isDoContinueGrapple isAutoDrinkEnabled isPerformingAction
zombie.characters.NetworkUser$AuthType - password google_auth two_factor
zombie.characters.NetworkZombieVariables$Flag - IsFakeDead IsLunger IsRunning IsCrawling IsSitAgainstWall IsReanimatedPlayer IsOnFire IsUseless IsOnFloor IsReanimatedForGrappleOnly IsCanWalk IsSkeleton IsFallOnFront IsAnimationRecording
zombie.characters.Side - FRONT BEHIND LEFT RIGHT
zombie.characters.Stance - Stealth Normal Haste
zombie.characters.SurvivorFactory$SurvivorType 3 Friendly Neutral Aggressive
zombie.characters.action.conditions.CharacterVariableCondition$Operator - Equal NotEqual Less Greater LessEqual GreaterEqual
zombie.characters.animals.behavior.BehaviorAction - EATTROUGH EATGROUND DRINKGROUND EATMOM DRINK FERTILIZE ENTERHUTCH FIGHTANIMAL DRINKFROMRIVER DRINKFROMPUDDLE EATGRASS
zombie.chat.ChatManager$Stage - notStarted starting working
zombie.chat.ChatMode - ServerMultiPlayer ClientMultiPlayer SinglePlayer
zombie.chat.ChatSettings$FontSize - NotDefine Small Medium Large
zombie.chat.defaultChats.WhisperChat$ChatStatus - None Creating PlayerNotFound
zombie.core.Colors$ColorSet 15 Game Standard ColorBlind
zombie.core.CreditsRole 70 HEAD_RACCOON FOUNDERS ART_DIRECTOR TECHNICAL_DIRECTOR PRODUCTION_DIRECTOR DESIGN_DIRECTOR MUSIC_ORIGINALLY_COMPOSED_BY LEAD_GAMEPLAY_PROGRAMMER LEAD_TECHNICAL_PROGRAMMER ENGINEERS ADDITIONAL_CODE PRODUCER ASSOCIATE_PRODUCER ARTISTS ENVIRONMENTAL_ARTISTS CONCEPT_ARTIST GRAPHIC_DESIGNER MARKETING_ARTIST ADDITIONAL_ARTISTS WRITER RESEARCH_AND_DEVELOPMENT LEAD_QA_TIS SENIOR_QA QUALITY_ASSURANCE_TESTERS HR SYSTEM_ADMINISTRATOR JUNIOR_SYSTEM_ADMINISTRATOR BACKUP_SYSADMIN TECH_SUPPORT LOCALISATION_LEAD LEAD_COMMUNITY_MANAGER COMMUNITY_MANAGERS COMMUNITY_MODERATORS OPERATIONS_MANAGER FINANCE DIRECTOR SENIOR_PROGRAMMER RENDERING_PROGRAMMER LEAD_PROGRAMMER UI_DESIGNER QUALITY_ASSURANCE SENIOR_SOFTWARE_DEVELOPER MIDDLE_SOFTWARE_DEVELOPER LEAD_QA QA LEAD_SOUND_DESIGNER_ARRIVAL TECHNICAL_SOUND_DESIGNER_ARRIVAL SOUND_SUPERVISOR SOUND_DESIGNER ASSOCIATE_SOUND_DESIGNER INTERACTIVE_MUSIC_COMPOSER SENIOR_PRODUCER HEAD_PRODUCER GENERAL_ARCADE SPECIAL_INFECTED SPECIAL_THANKS CONTRIBUTORS WIKI_ADMIN LOCALIZATION TMG_UA TMG_PT TMG_CH TMG_CN TMG_DA TMG_DE TMG_FI TMG_HU TMG_IT TMG_KO TMG_NL TMG_NO TMG_PL WIKI_EDITORS HEAD_FQA QA_PROJECT_MANAGER LEAD_QA_USS SENIOR_QA_TECHNICIANS QA_TECHNICIANS ADDITIONAL_SUPPORT IN_LOVING_MEMORY_OF
zombie.core.CreditsRoleGroup 69 EXECUTIVES_AND_LEADERSHIP MUSIC_BY PROGRAMMING_TEAM CREATIVE_TEAM RESEARCH_AND_DEVELOPMENT PRODUCTION QUALITY_ASSURANCE ADMINISTRATION VERTEX_BREAK SOUND_ARRIVAL GENERAL_ARCADE TEA USS CONTRIBUTORS LOCALIZATION TMG TOOLS IN_LOVING_MEMORY_OF
zombie.core.IntegrityReport$JarStatus - NOT_A_JAR ORIGINAL UNVERIFIED TAMPERED
zombie.core.IntegrityReport$Problem - JAR_UNREADABLE JAR_MANIFEST_MISSING JAR_ENTRY_MODIFIED JAR_ENTRY_MISSING JAR_ENTRY_UNSIGNED JAR_ENTRY_FOREIGN_SIGNER CLASSPATH_EXTRA AGENT ERROR
zombie.core.SpriteRenderer$WallShaderTexRender - All LeftOnly RightOnly
zombie.core.Styles.FloatList$ExpandStyle - Slow Normal Fast
zombie.core.TradingState 73 WindowWasClosed DealWasSealed DealWasUnsealed DealWasFinalized
zombie.core.Transaction$TransactionState - Reject Request Accept Done
zombie.core.WordsFilter$WordType - None Good Bad
zombie.core.backup.ZipBackup$ArchiveResult - WRITTEN FAILED PREVIOUS_BACKUP_DAMAGED
zombie.core.backup.ZipBackup$BackupTypes - period startup version
zombie.core.math.PZMath$SideOfLine - Left OnLine Right
zombie.core.math.interpolators.LerpType - Linear EaseOutQuad EaseInQuad EaseOutInQuad
zombie.core.opengl.ShaderUniformSetter$Type - NIL Uniform1f Uniform2f Uniform3f Uniform4f Uniform1i Uniform2i Uniform3i Uniform4i
zombie.core.opengl.ShaderUnit$Type - Vert Frag
zombie.core.physics.CarController$ControlState - NoControl Braking Forward Reverse
zombie.core.physics.RagdollBodyPart - BODYPART_PELVIS BODYPART_SPINE BODYPART_HEAD BODYPART_LEFT_UPPER_LEG BODYPART_LEFT_LOWER_LEG BODYPART_RIGHT_UPPER_LEG BODYPART_RIGHT_LOWER_LEG BODYPART_LEFT_UPPER_ARM BODYPART_LEFT_LOWER_ARM BODYPART_RIGHT_UPPER_ARM BODYPART_RIGHT_LOWER_ARM BODYPART_COUNT
zombie.core.physics.RagdollController$SimulationState - UNKNOWN ACTIVE_TAG ISLAND_SLEEPING WANTS_DEACTIVATION DISABLE_DEACTIVATION DISABLE_SIMULATION
zombie.core.physics.RagdollJoint - JOINT_PELVIS_SPINE JOINT_SPINE_HEAD JOINT_LEFT_HIP JOINT_LEFT_KNEE JOINT_RIGHT_HIP JOINT_RIGHT_KNEE JOINT_LEFT_SHOULDER JOINT_LEFT_ELBOW JOINT_RIGHT_SHOULDER JOINT_RIGHT_ELBOW JOINT_COUNT
zombie.core.properties.FasciaEdge - West North East South NorthWestCorner NorthEastCorner SouthEastCorner SouthWestCorner NorthAndWest NorthAndEast SouthAndEast SouthAndWest
zombie.core.properties.IsoObjectChange 14 ENERGY LIGHT_RADIUS CONTAINERS CONTAINER CONTAINER_CUSTOM_TEMPERATURE NAME REPLACE_WITH USES_EXTERNAL_WATER_SOURCE EMPTY_TRASH SPRITE STATE WASHER_STATE DRYER_STATE MODE BECOME_SKELETON ANIMAL_ROT_STAGE ZOMBIE_ROT_STAGE OBJECT_ID ADD_SHEET REMOVE_SHEET SET_CURTAIN_OPEN ADD_ITEM ADD_ITEM_OF_TYPE ADD_RANDOM_DAMAGE_FROM_ZOMBIE ADD_ZOMBIE_KILL REMOVE_ITEM REMOVE_ITEM_ID REMOVE_ITEM_TYPE REMOVE_ONE_OF REANIMATED_ID SHOVE WAKE_UP MECHANIC_ACTION_DONE EXIT_VEHICLE STOP_BURNING VEHICLE_NO_KEY ROTATE LIGHT_SOURCE PAINTABLE SWAP_ITEM PLAY_GAIN_EXPERIENCE_LEVEL_SOUND SET_HALO_NOTE COUGH VEHICLE_HIT_OBJECT
zombie.core.properties.IsoPropertyType 13 ISO_TYPE IS_MOVE_ABLE OPEN_TILE_OFFSET WINDOW_LOCKED SMASHED_TILE_OFFSET GLASS_REMOVED_OFFSET GARAGE_DOOR DOUBLE_DOOR ENERGY LIGHT_RADIUS RED_LIGHT GREEN_LIGHT BLUE_LIGHT CONNECT_X CONNECT_Y CONTAINER CUSTOM_NAME GROUP_NAME CONTAINER_CAPACITY CONTAINER_POSITION FACING FUEL_AMOUNT WATER_AMOUNT MAXIMUM_WATER_AMOUNT PROPANE_TANK DAMAGED_SPRITE CAN_ATTACH_ANIMAL CONTAINER_CLOSE_SOUND CONTAINER_OPEN_SOUND CONTAINER_PUT_SOUND CONTAINER_TAKE_SOUND IS_FRIDGE DOOR_TRANS STREETLIGHT FOOTSTEP_MATERIAL ENTITY_SCRIPT_NAME ATTACHED_SE WINDOW_W WINDOW_FRAME_W WINDOW_N WINDOW_FRAME_N IGNORE_SURFACE_SNAP HOPPABLE_W THUMP_SOUND DOOR_SOUND HOPPABLE_N TIE_SHEET_ROPE IS_PAINTABLE IS_TABLE FORCE_SINGLE_ITEM BUSH ROOF_WALL_START SLOPED_SURFACE_HEIGHT_MAX IS_GRID_EXTENSION_TILE SOLID TAINTED_WATER ATTACHED_SURFACE IS_TABLE_TOP ATTACHED_W WHEELIE_BIN WALL_SE WEST_ROOF_M MICROWAVE NO_WALL_LIGHTING SURFACE AMBIENT_SOUND ATTACHED_E ITEM_HEIGHT NATURE_FLOOR BLOCKS_PLACEMENT GRIME_TYPE ATTACHED_N ATTACHED_CEILING SCRAP_USE_TOOL ATTACHED_S E_OFFSET WEST_ROOF_T CUT_N CURTAIN_W BED_TYPE CURTAIN_S RENDER_LAYER FORCE_RENDER ATTACHED_TO_GLASS CORNER_NORTH_WALL IS_WATER_COLLECTOR WEST_ROOF_B SLOPED_SURFACE_DIRECTION VEGETATION MINIMUM_CAR_SPEED_DMG CUT_W CORNER_WEST_WALL BED TV FREEZER_POSITION STAIRS_MW GENERATOR_SOUND MATERIAL_TYPE WALL_OVERLAY CLIMB_SHEET_TOP_E STAIRS_MN SIGNAL ATTACHED_NW STACK_REPLACE_TILE_OFFSET CLIMB_SHEET_TOP_S CUTAWAY_HINT CLIMB_SHEET_TOP_W CLIMB_SHEET_TOP_N CANT_CLIMB DOOR_WALL_W_TRANS WALL_W_TRANS DOOR_WALL_N STOP_CAR HAS_LIGHT_ON_SPRITE DOOR_WALL_W SINK_TYPE IS_TRASH_CAN CUSTOM_ITEM MOVE_WITH_WIND FLOOR_HEIGHT PICK_UP_TOOL SOLID_FLOOR TRANSPARENT_FLOOR IS_FLOOR_ATTACHED WALL_NW BLOCK_RAIN WIND_TYPE FLOOR_MATERIAL W_OFFSET FLOOR_ATTACHMENT_S CHAIR_W BURNT_TILE MATERIAL FLOOR_ATTACHMENT_W CHAIR_E FASCIA_EDGE CHAIR_S PHYSICS_SHAPE CHAIR_N IS_HIGH TALL_HOPPABLE_N INVISIBLE FORCE_FADE TALL_HOPPABLE_W FLOOR_ATTACHMENT_E PHYSICS_MESH IS_STACKABLE FLOOR_ATTACHMENT_N IS_SURFACE_OFFSET CAN_BE_REMOVED LIGHT_SWITCH SLOPED_SURFACE_HEIGHT_MIN NO_FREEZER PICK_UP_LEVEL SPEAR_ONLY_ATTACK_THROUGH IS_EAVE FENCE_TYPE_HIGH DOOR_WALL_N_TRANS SEAT_MATERIAL N_OFFSET CURTAIN_SOUND PICK_UP_WEIGHT WALL_N WALL_W PLACE_TOOL FENCE_TYPE_LOW MOVEMENT ROOF_GROUP MOVE_TYPE WALL_TYPE DIAMOND_FLOOR ALWAYS_DRAW S_OFFSET FORCE_LOCKED COLLIDE_N FORCE_AMBIENT INTERIOR_SIDE GENERIC_CRAFTING_SURFACE SOLID_TRANS WATER_PIPED PAINTING_TYPE COLLIDE_W IS_LOW CURTAIN_E WALL_N_TRANS CAN_BREAK CURTAIN_N FREEZER CAN_SCRAP TREE DOUBLE_DOOR_1 WATER IS_MIRROR DOUBLE_DOOR_2 TILE_OVERLAY STAIRS_TW STAIRS_TN FREEZER_CAPACITY MATERIAL_2 FLOOR_OVERLAY HIT_BY_CAR EXTERIOR MATERIAL_3 FIRE_REQUIREMENT SCRAP_USE_SKILL IS_CLOSED_STATE SPRITE_GRID_POS DOOR_N NEVER_CUTAWAY CLIMB_SHEET_E DOOR_FR_W ATTACHED_FLOOR CAN_BE_CUT WALL_OBJECT_ALLOW_DOORFRAME DOOR_W DOOR_FR_N CLIMB_SHEET_W STAIRS_BW CLIMB_SHEET_S CLIMB_SHEET_N LIVING_ROOM STAIRS_BN TREAT_AS_WALL_ORDER WALL_NW_TRANS CLOSE_SNEAK_BONUS SCRAP_SIZE GRASS_FLOOR SNOW_TILE WALL MAKE_WINDOW_INVINCIBLE LADDER_N LADDER_S LADDER_E LADDER_W COUNTERTOP COUNTERTOP_ATTACH FITS_BENEATH_COUNTERTOP CAR_SLOW_FACTOR
zombie.core.properties.TileProperties$SurfaceFlag - INVALID ISOFFSET ISTABLE ISTABLETOP
zombie.core.raknet.UdpConnection$ChecksumState - Init Different Done
zombie.core.raknet.UdpConnection$ConnectionType - Disconnected UDPRakNet Steam
zombie.core.raknet.VoiceManagerData$VoiceDataSource - Unknown Voice Radio Cheat
zombie.core.rendering.ShaderParameter$ParameterTypes - Bool Int Float Vector2 Vector3 Vector4 Matrix3 Matrix4 Texture IntArray FloatArray Vector2Array Vector3Array Vector4Array Matrix3Array Matrix4Array TextureArray
zombie.core.skinnedmodel.advancedanimation.AnimationVariableType - Void String Float Int Boolean
zombie.core.skinnedmodel.advancedanimation.debug.AnimatorDebugMonitor$LogType - DEFAULT LAYER NODE TRACK VAR MAX
zombie.core.skinnedmodel.advancedanimation.events.GlobalAnimEvent - Turn180Started Turn180TargetChanged
zombie.core.skinnedmodel.advancedanimation.events.LocalAnimEvent - ActiveAnimLoopedEvent ActiveNonLoopedAnimFadeOutEvent ActiveAnimFinishingEvent ActiveNonLoopedAnimFinishedEvent NoAnimConditionsPass
zombie.core.skinnedmodel.model.CharacterMask$Part - Head Torso Pelvis LeftArm LeftHand RightArm RightHand LeftLeg LeftFoot RightLeg RightFoot Dress Chest Waist Belt Crotch
zombie.core.skinnedmodel.model.IsoObjectModelDrawer$RenderStatus - NoModel Failed Loading Ready
zombie.core.skinnedmodel.model.ItemModelRenderer$RenderStatus - NoModel Failed Loading Ready
zombie.core.skinnedmodel.model.ModelFileExtensionType - None X Fbx glTF Txt
zombie.core.skinnedmodel.model.ModelInstance$FrameLightBlendStatus - In During Out
zombie.core.skinnedmodel.model.ModelLoader$LoadMode - Version ModelName VertexStrideElementCount VertexStrideSize VertexStrideData VertexCount VertexBuffer NumberOfFaces FaceData NumberOfBones SkeletonHierarchy BindPose InvBindPose SkinOffsetMatrices NumberOfAnims Anim
zombie.core.skinnedmodel.model.SkeletonBone - Dummy01 Bip01 Bip01_Pelvis Bip01_Spine Bip01_Spine1 Bip01_Neck Bip01_Head Bip01_L_Clavicle Bip01_L_UpperArm Bip01_L_Forearm Bip01_L_Hand Bip01_L_Finger0 Bip01_L_Finger1 Bip01_R_Clavicle Bip01_R_UpperArm Bip01_R_Forearm Bip01_R_Hand Bip01_R_Finger0 Bip01_R_Finger1 Bip01_BackPack Bip01_L_Thigh Bip01_L_Calf Bip01_L_Foot Bip01_L_Toe0 Bip01_R_Thigh Bip01_R_Calf Bip01_R_Foot Bip01_R_Toe0 Bip01_DressFront Bip01_DressFront02 Bip01_DressBack Bip01_DressBack02 Bip01_Prop1 Bip01_Prop2 Translation_Data BONE_COUNT None
zombie.core.skinnedmodel.model.VertexBufferObject$BeginMode - Triangles
zombie.core.skinnedmodel.model.VertexBufferObject$VertexType - VertexArray NormalArray ColorArray IndexArray TextureCoordArray TangentArray BlendWeightArray BlendIndexArray Depth
zombie.core.skinnedmodel.model.WorldItemAtlas$ItemParams$FoodState - Normal Cooked Burnt Rotten
zombie.core.skinnedmodel.model.jassimp.JAssImpImporter$LoadMode - Normal StaticMesh AnimationOnly
zombie.core.sprite.RenderStateSlot - Populating Ready Rendering
zombie.core.textures.PNGDecoder$Format - ALPHA LUMINANCE LUMINANCE_ALPHA RGB RGBA BGRA ABGR
zombie.core.textures.TextureDraw$Type - glDraw glBuffer glStencilFunc glAlphaFunc glStencilOp glEnable glDisable glColorMask glStencilMask glClear glBindFramebuffer glBlendFunc glDoStartFrame glDoStartFrameText glDoEndFrame glTexParameteri StartShader glLoadIdentity glGenerateMipMaps glBind glViewport DrawModel DrawSkyBox DrawWater DrawPuddles DrawParticles ShaderUpdate BindActiveTexture glBlendEquation glDoStartFrameFx glDoEndFrameFx glIgnoreStyles glClearColor glBlendFuncSeparate glDepthMask doCoreIntParam drawTerrain pushIsoView popIsoView FBORenderChunkEnd FBORenderChunkStart glDoStartFrameNoZoom glDoStartFrameFlipY releaseFBORenderChunkLock glDepthFunc glClearDepth NewFrame DrawQueued RenderQueued DrawImGui BeginProfile EndProfile
zombie.core.utils.Bits$CompareOption - ContainsAll HasEither NotHas
zombie.core.utils.ByteBlock$Mode - Save Load
zombie.core.znet.SteamWorkshopItem$ItemState - None Subscribed LegacyItem Installed NeedsUpdate Downloading DownloadPending
zombie.debug.DebugType 16 General Packet NetworkFileDebug Network ZNet DetailedInfo Lua LuaObject GameOption Mod Sound Zombie Combat Objects Fireplace Radio MapLoading Clothing Animation AnimationDetailed AnimationLayers Asset Script Shader Sprite Input Recipe ActionSystem ActionSystemEvents IsoRegion FileIO Multiplayer Damage Death Discord Statistic Vehicle VehicleHit Voice Checksum Animal ItemPicker CraftLogic Action Entity Lightning Grapple ExitDebug BodyDamage Xml Physics Ballistics Ragdoll PZBullet ModelManager LoadAnimation Zone WorldGen Foraging Saving Fluid Energy Translation Moveable Basement FallDamage ImGui CharacterTrait ISUI ISUIStackTrace FaceLocationFix Context ClientCommand VehicleClientCommand UnitTest AnimationRecorder
zombie.debug.LogSeverity 17 Trace Noise Debug General Warning Error Off
zombie.debug.debugWindows.ScenePanel$ObjectTreeSort - None Distance ID
zombie.entity.ComponentType 18 Attributes FluidContainer SpriteConfig Lua Parts Signals Script UiConfig CraftLogic FurnaceLogic TestComponent MashingLogic DryingLogic MetaTag Resources CraftBench CraftRecipe Durability DryingCraftLogic ContextMenuConfig SpriteOverlayConfig CraftBenchSounds WallCoveringConfig Undefined
zombie.entity.EngineEntityManager$EntityOperation$Type - Add Remove RemoveAll
zombie.entity.GameEntityType 19 IsoObject InventoryItem VehiclePart IsoMovingObject Template MetaEntity
zombie.entity.SystemManager$SystemOperation$Type - Add Remove UpdateMembership
zombie.entity.components.attributes.Attribute$UI$Display - Visible Hidden
zombie.entity.components.attributes.Attribute$UI$DisplayAsBar - Default ForceIfBounds Never
zombie.entity.components.attributes.AttributeValueType 20 Boolean String Float Double Byte Short Int Long Enum EnumSet EnumStringSet
zombie.entity.components.crafting.BaseCraftingLogic$CachedRecipeComparator$CompareMode - NAME LAST_USED MOST_USED
zombie.entity.components.crafting.BaseCraftingLogic$FilterStringMatchType - EXACT STARTSWITH PARTS_ALL_EXACT PARTS_ALL_STARTWITH CONTAINS NONE
zombie.entity.components.crafting.CraftLogicUILogic$RecipeComparator$CompareMode - NAME LAST_USED MOST_USED
zombie.entity.components.crafting.CraftMode 24 Handcraft Automation
zombie.entity.components.crafting.FluidMatchMode 25 Exact Primary Mixture Anything
zombie.entity.components.crafting.InputFlag 26 HandcraftOnly AutomationOnly IsFull NotFull ItemIsUses ItemIsFluid ItemIsEnergy IsEmpty NotEmpty Prop1 Prop2 ToolLeft ToolRight IsDamaged IsUndamaged IsWholeFoodItem IsEmptyContainer IsUncookedFoodItem IsCookedFoodItem IsNotDull IsHeadPart IsSharpenable DontPutBack InheritColor InheritCondition InheritEquipped InheritSharpness InheritHeadCondition MayDegrade MayDegradeLight MayDegradeVeryLight MayDegradeHeavy SharpnessCheck InheritUses InheritUsesAndEmpty InheritFood InheritFoodAge InheritCooked InheritModelVariation InheritWeight InheritName InheritFreezingTime DontInheritCondition AllowFrozenItem AllowRottenItem NoBrokenItems AllowDestroyedItem IsWorn IsNotWorn InheritAmmunition CopyClothing AllowFavorite InheritFavorite FakeOutput DontReplace CanBeDoneFromFloor ItemCount IsExclusive RecordInput DontRecordInput ResearchInput IsBlunt HasOneUse HasNoUses IsSealed IsNotSealed Unseal EquipSecondary SetActivated
zombie.entity.components.crafting.ItemApplyMode 27 Normal Keep Destroy
zombie.entity.components.crafting.OutputFlag 28 HandcraftOnly AutomationOnly IsEmpty ForceEmpty AlwaysFill RespectCapacity IsBlunt HasOneUse HasNoUses DontInheritCondition EquipSecondary SetActivated
zombie.entity.components.crafting.StartMode 29 Manual Automatic Passive
zombie.entity.components.crafting.recipe.CraftRecipeListNode$CraftRecipeListNodeExpandedState 22 CLOSED PARTIAL OPEN
zombie.entity.components.crafting.recipe.CraftRecipeListNode$CraftRecipeListNodeType 21 GROUP RECIPE
zombie.entity.components.crafting.recipe.CraftRecipeManager$FilterMode - Name ModName Tags InputName OutputName
zombie.entity.components.fluids.FluidCategory 31 Beverage Alcoholic Hazardous Medical Industrial Colors Dyes HairDyes Paint Fuel Poisons Water
zombie.entity.components.fluids.FluidFilter$FilterType 32 Whitelist Blacklist
zombie.entity.components.fluids.FluidType 30 Water Petrol RubbingAlcohol TaintedWater Beer Whiskey SodaPop Coffee Tea Wine Bleach Blood Honey Mead Acid SpiffoJuice SecretFlavoring CarbonatedWater CowMilk SheepMilk CleaningLiquid AnimalBlood AnimalGrease Dye HairDye Paint PoisonWeak PoisonNormal PoisonStrong PoisonPotent AnimalMilk Modded None
zombie.entity.components.fluids.PoisonEffect 33 None Mild Medium Severe Extreme Deadly
zombie.entity.components.lua.LuaComponent$LuaCall - OnCanStartReason OnCanStart OnStart OnUpdate OnCancel OnFinish OnEvent OnInfoUI OnInitUI OnUpdateUI OnButtonClickUI
zombie.entity.components.resources.ResourceChannel 34 NO_CHANNEL Channel_Red Channel_Yellow Channel_Blue Channel_Orange Channel_Green Channel_Purple Channel_Cyan Channel_Magenta
zombie.entity.components.resources.ResourceFlag 35 AutoDecay Temporary
zombie.entity.components.resources.ResourceIO 36 Input Output Any
zombie.entity.components.resources.ResourceType 37 Item Fluid Energy Any
zombie.entity.energy.EnergyType 38 None Electric Mechanical Thermal Steam VoidEnergy Modded
zombie.entity.events.ComponentEventType 39 OnContentsChanged
zombie.entity.events.EntityEventType 40 AddedToWorld
zombie.entity.network.EntityPacketType - UpdateUsingPlayer SyncGameEntity RequestSyncGameEntity CraftLogicSync CraftLogicSyncFull CraftLogicStartRequest CraftLogicStopRequest MashingLogicSync MashingLogicSyncFull MashingLogicStartRequest MashingLogicStopRequest ResourcesSync
zombie.entity.network.PacketGroup - GameEntity Generic CraftLogic Resources MashingLogic
zombie.fileSystem.FileSeekMode - BEGIN END CURRENT
zombie.gameStates.ConnectToServerState$State - Start TestTCP WorkshopInit WorkshopQuery WorkshopConfirm ServerWorkshopItemScreen WorkshopUpdate CheckMods Finish Exit
zombie.gameStates.ConnectToServerState$WorkshopItemState - CheckItemState SubscribePending DownloadPending Ready Fail
zombie.gameStates.GameStateMachine$StateAction - Continue Remain Yield
zombie.gizmo.Axis - None X Y Z XY XZ YZ
zombie.gizmo.GridPlane - XY XZ YZ
zombie.gizmo.TransformMode 41 Global Local
zombie.gizmo.View - Left Right Top Bottom Front Back UserDefined
zombie.input.AimingMode - UNARMED UNARMED_TARGET_FOUND MELEE MELEE_TARGET_FOUND RANGED RANGED_TARGET_FOUND RANGED_PRECISE RANGED_PRECISE_TARGET_FOUND NOT_AIMING
zombie.input.ControllerButtonStyle - XBOX PS4 STEAMDECK
zombie.input.JoypadAxis1d 5 LeftTrigger RightTrigger LeftStickX LeftStickY RightStickX RightStickY
zombie.input.JoypadAxis2d 6 LeftStick RightStick
zombie.input.JoypadButton 4 A B X Y LeftStick RightStick LeftBump RightBump Back Start Guide DPadLeft DPadRight DPadUp DPadDown
zombie.inventory.ItemPickInfo$Caller - FillContainer FillContainerType RollProceduralItem RollItem DoRollItem RollContainerItem Unknown
zombie.inventory.types.Clothing$ClothingPatchFabricType 42 Cotton Denim Leather
zombie.inventory.types.Clothing$WetDryState - Invalid Dryer Wetter
zombie.iso.Helicopter$State - Arriving Hovering Searching Leaving
zombie.iso.InstanceTracker$Format - TEXT CSV
zombie.iso.InstanceTracker$Sort - NONE KEY COUNT
zombie.iso.IsoCell$BuildingSearchCriteria - Food Defense Wood Weapons General
zombie.iso.IsoChunk$JobType - None Convert SoftReset
zombie.iso.IsoChunk$PhysicsShapes - Solid WallN WallW WallS WallE Tree Floor StairsMiddleNorth StairsMiddleWest SolidStairs FIRST_MESH
zombie.iso.IsoDirections 47 N NW W SW S SE E NE
zombie.iso.IsoGridOcclusionData$OccluderType - Unknown NotFull Full
zombie.iso.IsoGridOcclusionData$OcclusionFilter - Left Right All
zombie.iso.IsoObject$VisionResult - NoEffect Blocked Unblocked
zombie.iso.LosUtil$TestResults - Clear ClearThroughOpenDoor ClearThroughWindow Blocked ClearThroughClosedDoor
zombie.iso.ParticlesFire$ZoneType - Rectangle Circle Line
zombie.iso.SpriteDetails.IsoFlagType 44 collideW collideN solidfloor noStart windowW windowN hidewalls exterior NoWallLighting doorW doorN transparentW transparentN WallOverlay FloorOverlay vegitation burning burntOut unflamable cutW cutN tableN tableNW tableW tableSW tableS tableSE tableE tableNE halfheight HasRainSplashes HasRaindrop solid trans pushable solidtrans invisible floorS floorE shelfS shelfE alwaysDraw ontable transparentFloor climbSheetW climbSheetN climbSheetTopN climbSheetTopW attachtostairs sheetCurtains waterPiped HoppableN HoppableW bed blueprint canPathW canPathN blocksight climbSheetE climbSheetS climbSheetTopE climbSheetTopS makeWindowInvincible water canBeCut canBeRemoved taintedWater smoke attachedN attachedS attachedE attachedW attachedFloor attachedSurface attachedCeiling attachedNW ForceAmbient WallSE WindowN WindowW FloorHeightOneThird FloorHeightTwoThirds CantClimb diamondFloor attachedSE TallHoppableW WallWTrans TallHoppableN WallNTrans container DoorWallW DoorWallN WallW WallN WallNW SpearOnlyAttackThrough forceRender open SpriteConfig BlockRain EntityScript isEave openAir HasLightOnSprite unlit NeverCutaway DoubleDoor1 DoubleDoor2 IsFloorAttached FloorAttachmentN FloorAttachmentS FloorAttachmentE FloorAttachmentW MAX
zombie.iso.SpriteDetails.IsoObjectType 45 normal jukebox wall stairsTW stairsTN stairsMW stairsMN stairsBW stairsBN UNUSED9 UNUSED10 doorW doorN lightswitch radio curtainN curtainS curtainW curtainE doorFrW doorFrN tree windowFN windowFW UNUSED24 WestRoofB WestRoofM WestRoofT isMoveAbleObject MAX
zombie.iso.areas.IsoRoomExit$ExitType - Door Window
zombie.iso.areas.isoregion.IsoRegionLogType 43 Normal Warn
zombie.iso.areas.isoregion.jobs.RegionJobType - SquareUpdate ChunkUpdate ApplyChanges ServerSendFullData DebugResetAllData
zombie.iso.enums.ChunkGenerationStatus - CORE MODDED WORLDGEN
zombie.iso.enums.MaterialType - Default Flesh Flesh_Hollow Concrete Plaster Stone Wood Wood_Solid Brick Metal Metal_Large Metal_Light Metal_Solid Glass Glass_Light Glass_Solid Cinderblock Plastic Ceramic Rubber Fabric Carpet Dirt Grass Gravel Sand Snow
zombie.iso.enums.MetaCellPresence - LOADED NOT_LOADED OUT_OF_BOUNDS
zombie.iso.fboRenderChunk.FBORenderCutaways$PlayerInRange - Unset True False
zombie.iso.fboRenderChunk.ObjectRenderLayer - None Floor Vegetation Corpse MinusFloor MinusFloorSE WorldInventoryObject Translucent TranslucentFloor TranslucentSE
zombie.iso.objects.GridSquareEdge 49 NORTH WEST SOUTH EAST
zombie.iso.objects.GridSquareEdgeFacingDirection 48 NORTH_SOUTH EAST_WEST
zombie.iso.objects.IsoDoor$DoorType - WeakWooden StrongWooden
zombie.iso.objects.IsoTelevision$Screens - OFFSCREEN TESTSCREEN DEFAULTSCREEN ALTERNATESCREEN
zombie.iso.objects.IsoTrap$ExplosionMode - Explosion Fire Smoke
zombie.iso.objects.IsoWindow$LockedHouseFrequency - Never ExtremelyRare Rare Sometimes Often VeryOften
zombie.iso.objects.IsoWindow$WindowType - SinglePane DoublePane
zombie.iso.objects.IsoZombieGiblets$GibletType - A B Eye
zombie.iso.objects.IsoZombieHead$GibletType - A B Eye
zombie.iso.objects.RenderEffectType - Hit_Tree_Shudder Vegetation_Rustle Hit_Door
zombie.iso.sprite.IsoReticleMode - CURSOR RETICLE
zombie.iso.weather.ClimateManager$ClimateNetAuth - Denied ClientOnly ServerOnly ClientAndServer
zombie.iso.weather.ThunderStorm$LightningState - Idle ApplyLightning
zombie.iso.weather.WeatherPeriod$StrLerpVal 46 Entry Target NextTarget None
zombie.iso.worldgen.WorldGenParams$Result - CLIENT NOT_PRESENT DONE
zombie.iso.worldgen.biomes.BiomeType$Bush - DRY REGULAR FAT NONE
zombie.iso.worldgen.biomes.BiomeType$Hygrometry - FLOODING RAIN DRY NONE
zombie.iso.worldgen.biomes.BiomeType$Landscape - LIGHT_FOREST FOREST PLAIN NONE
zombie.iso.worldgen.biomes.BiomeType$OreLevel - VERY_LOW LOW MEDIUM HIGH VERY_HIGH NONE
zombie.iso.worldgen.biomes.BiomeType$Plant - FLOWER GRASS NONE
zombie.iso.worldgen.biomes.BiomeType$Temperature - COLD MEDIUM HOT NONE
zombie.iso.worldgen.biomes.FeatureType - GROUND PLANT BUSH TREE ORE
zombie.iso.worldgen.blending.BlendDirection - NORTH SOUTH WEST EAST
zombie.iso.worldgen.enums.TileLookup - NO_FEATURES NO_SPECIFIC_TYPE FEATURES_LIST_EMPTY NO_FEATURE TILE_GROUPS_EMPTY TOO_BIG CANT_BE_PLACED ALREADY_PLACED SUCCESS
zombie.iso.worldgen.enums.TileReplacement - SUCCESS FAILURE PENDING DELETE
zombie.iso.worldgen.maps.BiomeMap$Type - BIOME ZONE
zombie.iso.worldgen.roads.RoadDirection - NS WE
zombie.iso.worldgen.utils.Direction - NORTH SOUTH WEST EAST NORTH_WEST NORTH_EAST SOUTH_WEST SOUTH_EAST
zombie.iso.zones.Zone$PolygonHit - OnEdge Inside Outside
zombie.iso.zones.ZoneGeometryType - INVALID Point Polyline Polygon
zombie.network.ConnectionManager$RequestType - connect connectCoop askPing askCustomizationData sendQR
zombie.network.CoopMaster$TerminationReason - NormalTermination Timeout
zombie.network.FakeClientManager$Client$State - CONNECT LOGIN CHECKSUM LOAD_PROFILE CREATE_PLAYER PLAYER_CONNECT RUN WAIT DISCONNECT QUIT
zombie.network.FakeClientManager$Movement$Motion - Aim Sneak Walk SneakRun Run Sprint Pedestrian Vehicle
zombie.network.FakeClientManager$Movement$Type - Stay Line Circle AIAttackZombies AIRunAwayFromZombies AIRunToAnotherPlayers AINormal
zombie.network.FakeClientManager$ZombieSimulator$Behaviour - Stay Normal Attack
zombie.network.GameClient$RequestState - Start Loading Complete
zombie.network.GameServer$MapRemotePlayerVisibility - NONE FACTION_ONLY FACTION_AND_VISIBLE_ONLY ALL
zombie.network.GameServerWorkshopItems$WorkshopInstallState - CheckItemState DownloadPending Ready Fail
zombie.network.NetChecksum$Comparer$State - Init SentTotalChecksum SentGroupChecksum SentFileChecksums Success Failed
zombie.network.NetworkVariables$ThumpType - TTNone TTDoor TTClaw TTBang
zombie.network.NetworkVariables$WalkType - WT1 WT2 WT3 WT4 WT5 WTSprint1 WTSprint2 WTSprint3 WTSprint4 WTSprint5 WTSlow1 WTSlow2 WTSlow3
zombie.network.NetworkVariables$ZombieState - Idle WalkToward TurnAlerted PathFind Sitting HitReaction HitReactionHit Thump ClimbFence Lunge Attack AttackNetwork AttackVehicle AttackVehicleNetwork Bumped ClimbWindow EatBody FaceTarget FakeDead FakeDeadAttack FakeDeadAttackNetwork FallDown Falling GetDown Getup Grappled HitWhileStaggered LungeNetwork OnGround StaggerBack WalkTowardNetwork AnimalAlerted AnimalDeath AnimalEating AnimalHutch AnimalTrailer AnimalWalk AnimalZone FakeZombieStay FakeZombieNormal FakeZombieAttack
zombie.network.PacketTypes$PacketType - Checksum Login LoginQueueRequest LoginQueueDone LoadPlayerProfile CreatePlayer PlayerConnect ConnectedPlayer ConnectCoop ConnectedCoop GoogleAuthKey GoogleAuth GoogleAuthRequest PlayerUpdateReliable PlayerUpdateUnreliable PlayerDataRequest HumanVisual SyncClothing SyncVisuals Equip AddXPMultiplier HaloText PlayerDeath ChangeSafety BodyDamageUpdate GameCharacterAttachedItem VariableSync SyncPlayerStats SyncPlayerFields ForageItemFound ForageRequestZone ForagePool ForageSpot PlayerDropHeldItems ClothingWetness RequestMedicalCheck AcceptMedicalCheck RejectMedicalCheck HiddenAuthors ServerMap SentChunk RequestZipList NotRequiredInZip RequestData ChunkNotReady ZombieList ZombieSimulationUnreliable ZombieSimulationReliable ZombieSynchronizationUnreliable ZombieSynchronizationReliable ZombieDeleteOnClient ZombieRequest ZombieStagger ZombieDeath SlowFactor ZombieControl Thump ZombieFall AnimalCommand AnimalOwnership AnimalPacket AnimalUpdateReliable AnimalUpdateUnreliable AnimalEvent AnimalDeath AnimalTracks AddTrack ManageAnimalTrackOnWorldMap VehicleRequest VehicleFullUpdate VehicleUpdate VehiclePhysicsReliable VehiclePhysicsUnreliable VehicleTowingAttach VehicleTowingDetach VehicleTowingState VehicleRemove VehicleCollide VehiclePassengerPosition VehiclePassengerRequest VehiclePassengerResponse VehicleEnter VehicleExit VehicleSwitchSeat VehicleSoundAddVehicle VehicleSoundRemoveVehicle VehicleSoundUpdateVehicle State Helicopter SmashWindow EatFood Drink BurnCorpse SneezeCough AddBlood RemoveBlood WakeUpPlayer EatBody ReadAnnotedMap ZombieHelmetFalling TimeSync SetMultiplier AccessDenied StartPause StopPause PlayerTimeout SyncClock SandboxOptions ServerQuit MessageForAdmin MetaData MetaGrid WorldMessage ReceiveCommand ReloadOptions Kicked Ping SpawnRegion WorldMapPlayerPosition WorldMap ItemTransaction GeneralAction NetTimedAction BuildAction FishingAction AddInventoryItemToContainer RemoveInventoryItemFromContainer ReplaceInventoryItemInContainer SyncItemDelete AddItemToMap AddObjectToMap AddCorpseToMap RemoveItemFromSquare RemoveCorpseFromMap RequestItemsForContainer RemoveContestedItemsFromInventory ItemStats AddBrokenGlass AddExplosiveTrap SledgehammerDestroy SyncPlayerAlarmClock SyncWorldAlarmClock SyncExtendedPlacement SyncItemActivated GlobalObjects ReceiveModData ReceiveContainerModData GlobalModData GlobalModDataRequest SyncItemFields SyncItemModData SyncHandWeaponFields PlayerHit PlayerHitSquare PlayerHitObject PlayerHitVehicle PlayerHitZombie PlayerHitPlayer PlayerHitAnimal ZombieHitPlayer AnimalHitPlayer AnimalHitAnimal AnimalHitThumpable ZombieHitThumpable VehicleHitZombie VehicleHitPlayer VehicleHitAnimal PlayerDamage PlayerStats PlayerHealth PlayerInjuries PlayerEffects PlayerXp AttackCollisionCheckPacket PlayerEmptyShot PlayerSteppedOnGlass HitStatistic PlaySound RangedWeaponSound LoopedRangedWeaponSound WorldSoundPacket AddAmbient ZombieSound PlayWorldSound StopSound PlaySoundEveryPlayer Statistics ScoreboardUpdate Weather StartRain StopRain ClimateManagerPacket SyncPuddles IsoRegionServerPacket IsoRegionClientRequestFullUpdate SyncNonPvpZone SyncThumpable SyncIsoObject ClientCommand ObjectModData ObjectChange BloodSplatter ZombieDescriptors StartFire StopFire UpdateItemSprite SendCustomColor SyncCompost GetModData SyncPerks SyncEquippedRadioFreq UpdateOverlaySprite AddAlarm ChangeTextColor SyncCustomLightSettings ChunkObjectStateResponse ChunkObjectStateRequest StartFishSplash FishingData ToxicBuilding AddItemInInventory PlayerInventory ExtraInfo Teleport InvMngReqItem InvMngRemoveItem InvMngUpdateItem ChangePlayerStats NetworkUsers PVPEvents RequestNetworkUsers NetworkUserAction BanUnbanUserAction TeleportUserAction TeleportToHimUserAction Roles RequestRoles RolesEdit RequestUserLog AddUserlog RemoveUserlog AddWarningPoint ConstructedZone RegisterZone SyncZone FactionInvite FactionAccept FactionRemoveMember FactionChangeOwner FactionChangeTag FactionChangeTitle FactionDisband FactionCreate FactionSync FactionStats AddTicket ViewedTicket ViewTickets RemoveTicket ViewBannedIPs ViewBannedSteamIDs RequestTrading AcceptTrading RejectTrading TradingUIAddItem TradingUIRemoveItem TradingUIUpdateState WarStateSync WarSync InitPlayerChat PlayerJoinChat PlayerLeaveChat ChatMessageFromPlayer ChatMessageToPlayer PlayerStartPMChat AddChatTab RemoveChatTab PlayerConnectedToChat PlayerNotFound SafehouseInvite SafehouseAccept SafehouseChangeMember SafehouseChangeOwner SafehouseChangeRespawn SafehouseChangeTitle SafehouseRelease SafehouseClaim SafezoneClaim SafehouseSync PopmanDebugCommand ServerDebugInfo ServerLOS WaveSignal PlayerListensChannel RadioServerData RadioDeviceDataState RadioPostSilenceEvent SyncRadioData BodyPartSync DebugStory SendItemListNet GameEntity SyncEntityResource
zombie.network.PlayerDownloadServer$EThreadCommand - RequestLargeArea RequestZipArray Quit
zombie.network.ServerLOS$UpdateStatus - NeverDone WaitingInLOS BusyInLOS ReadyInLOS BusyInMain ReadyInMain
zombie.network.ServerMap$EThreadCommand - SaveCell Quit
zombie.network.Userlog$UserlogType 65 AdminLog Kicked Banned DupeItem LuaChecksum WarningPoint UnauthorizedPacket SuspiciousActivity
zombie.network.WarManager$State 51 Ended Started Blocked Refused Claimed Accepted Canceled
zombie.network.anticheats.AntiCheat - Safety HitVehicle HitLongDistance HitShortDistance HitWeapon PacketRakNet PacketException PacketType XPUpdate ChecksumUpdate Target PlayerUpdate VehicleEnter Power Capability SafeHouseOwner SafeHouseMember SafeHousePlayer Speed NoClip None
zombie.network.chat.ChatType - notDefined general whisper say shout faction safehouse radio admin server
zombie.network.fields.ContainerID$ContainerType 50 Undefined DeadBody WorldObject IsoObject ObjectContainer ObjectInVehicle Vehicle PlayerInventory InventoryContainer Floor
zombie.network.fields.character.CharacterID$CharacterType - UNKNOWN PLAYER ZOMBIE ANIMAL
zombie.network.fields.character.PlayerVariables$NetworkPlayerVariableIDs - IdleSpeed WalkInjury WalkSpeed DeltaX DeltaY AttackVariationX AttackVariationY targetDist autoShootVarX autoShootVarY recoilVarX recoilVarY ShoveAimX ShoveAimY
zombie.network.id.ObjectIDType - Unknown Player Zombie Item Container DeadBody Vehicle
zombie.network.packets.BanUnbanUserActionPacket$Command - Kick Ban UnBan BanIP UnBanIP UnBanIPOnly BanSteamID UnBanSteamID
zombie.network.packets.BodyDamageUpdatePacket$Type - START_UPDATING STOP_UPDATING UPDATE
zombie.network.packets.EquipPacket$HandStatus - Nothing ItemExist SameItemAsPrimary
zombie.network.packets.NetworkUserActionPacket$Command - Add Delete ResetTOTPSecret ResetPassword SetPassword SetRole
zombie.network.packets.RequestDataPacket$RequestID - ConnectionDetails ZombieOutfitDescriptors PlayerZombieDescriptors RadioData WorldMap PlayerVisited
zombie.network.packets.RequestDataPacket$RequestType - None Request FullData PartData PartDataACK
zombie.network.packets.RolesEditPacket$Command - AddRole DeleteRole SetupRole SetDefaultRole MoveRole
zombie.network.packets.StopFirePacket$Type - GridSquare Player Zombie
zombie.network.packets.TeleportToHimUserActionPacket$Command - TeleportToHim
zombie.network.packets.TeleportUserActionPacket$Command - Teleport
zombie.network.packets.VariableSyncPacket$VariableType - String Boolean Float
zombie.network.packets.actions.AnimalEventPacket$EventType - EventAlerted EventClimbFence EventEating Unknown
zombie.network.packets.actions.SmashWindowPacket$Action - smashWindow removeBrokenGlass
zombie.network.packets.character.AnimalCommandPacket$Type - None AddAnimalFromHandsInTrailer AddAnimalInTrailer RemoveAnimalFromTrailer RemoveAndGrabAnimalFromTrailer AttachAnimalToPlayer AttachAnimalToTree PickupAnimal ButcherAnimal FeedAnimalFromHand HutchGrabAnimal HutchGrabCorpseAction DropAnimal HutchRemoveAnimal UpdateGenome PickupAnimalFromTrap
zombie.network.packets.character.PlayerDropHeldItemsPacket$Flag - dropPrimary dropSecondary isThrow
zombie.network.packets.character.PlayerDropHeldItemsPacket$Flags - dropPrimary dropSecondary dropBothHeldItems throwPrimaryItem
zombie.network.packets.connection.QueuePacket$MessageType - None ConnectionImmediate PlaceInQueue
zombie.pathfind.CollideWithObstacles$EdgeRingHit - OnEdge Inside Outside
zombie.pathfind.CollideWithObstaclesPoly$EdgeRingHit - OnEdge Inside Outside
zombie.pathfind.EdgeRingHit - OnEdge Inside Outside
zombie.pathfind.MoverType - Animal Player Zombie
zombie.pathfind.PathFindBehavior2$BehaviorResult 62 Working Failed Succeeded
zombie.pathfind.PathFindBehavior2$Goal - None Character Location Sound VehicleAdjacent VehicleArea VehicleSeat SitOnFurniture GrabCorpse
zombie.pathfind.extra.BorderStatus - OPEN WALL OUT_OF_RANGE
zombie.pathfind.extra.Direction - NORTH SOUTH WEST EAST NORTH_WEST NORTH_EAST SOUTH_WEST SOUTH_EAST
zombie.popman.ZombieStateFlag - Initialized Crawling CanWalk FakeDead CanCrawlUnderVehicle ReanimatedForGrappleOnly
zombie.radio.ChannelCategory 52 Undefined Radio Television Military Amateur Bandit Emergency Other
zombie.radio.GameMode - SinglePlayer Server Client
zombie.randomizedWorld.randomizedZoneStory.RandomizedZoneStoryBase$ZoneType - Forest Beach Lake Baseball MusicFestStage MusicFest NewsStory Duke FrankHemingway KirstyKormick SirTwiggy JackieJaye
zombie.scripting.ScriptLoadMode - Init Reload
zombie.scripting.ScriptType 60 EntityComponent VehicleTemplate EntityTemplate Item Recipe UniqueRecipe EvolvedRecipe Fixing AnimationMesh Mannequin Model SpriteModel Sound SoundTimeline Vehicle RuntimeAnimation VehicleEngineRPM ItemConfig Entity XuiLayout XuiStyle XuiDefaultStyle XuiColor XuiSkin XuiConfig ItemFilter CraftRecipe FluidFilter StringList EnergyDefinition FluidDefinition PhysicsShape TimedAction Ragdoll PhysicsHitReaction Clock CharacterTraitDefinition CharacterProfessionDefinition
zombie.scripting.ScriptType$Flags - Clear FromList CacheFullType ResetExisting RemoveLoadError SeekImports ResetOnceOnReload AllowNewScriptDiscoveryOnReload NewInstanceOnReload
zombie.scripting.entity.components.crafting.CraftRecipe$LuaCall - OnTest OnStart OnUpdate OnCreate OnFailed
zombie.scripting.itemConfig.enums.RootType - Attribute FluidContainer LuaFunc
zombie.scripting.itemConfig.enums.SelectorType - Default Zone Room Container Tile WorldAge Situated Vehicle OnCreate None
zombie.scripting.itemConfig.enums.SituatedType - None Interior Exterior Shop Junk
zombie.scripting.itemConfig.generators.GeneratorEnumSetAttribute$Mode - Set Add Remove
zombie.scripting.itemConfig.generators.GeneratorEnumStringSetAttribute$Mode - Set Add Remove
zombie.scripting.objects.ActionSoundTime 53 ACTION_START ANIMATION_EVENT ANIMATION_START
zombie.scripting.objects.AnimalFeedType - ANIMAL_FEED GRASS NUTS SEEDS
zombie.scripting.objects.AttachmentType - BEDROLL BIG_BLADE BIG_WEAPON GUITAR GUITAR_ACOUSTIC HAMMER HOLSTER HOLSTER_SMALL KNIFE MEAT_CLEAVER NIGHTSTICK NOT_KNIFE PAN RACKET RIFLE SAUCEPAN SCREWDRIVER SHOVEL SWORD WALKIE WEBBING WRENCH BEDROLL_BOTTOM BEDROLL_BOTTOM_ALICE BEDROLL_BOTTOM_BIG HOLSTER_ANKLE HOLSTER_LEFT HOLSTER_RIGHT HOLSTER_SHOULDER SMALL_BELT_LEFT SMALL_BELT_RIGHT WEBBING_LEFT WEBBING_RIGHT
zombie.scripting.objects.CoverType - HARDCOVER SOFTCOVER BOTH
zombie.scripting.objects.CraftRecipeCategory - ARMOR ASSEMBLY BLACKSMITHING BLADE CARPENTRY CARVING COOKING COOKWARE ELECTRICAL FARMING FISHING GLASSMAKING KNAPPING MASONRY MEDICAL METALWORKING MISCELLANEOUS PACKING POTTERY REPAIR TAILORING TOOLS WEAPONRY
zombie.scripting.objects.CraftRecipeGroup 23 OPEN_BOX
zombie.scripting.objects.CraftRecipeTag - ADVANCED_FORGE ADVANCED_FURNACE ANY_SURFACE_CRAFT AUTO_ROTATE BURN_WOOD CANNOT_BE_RESEARCHED CAN_ALWAYS_BE_RESEARCHED CAN_BE_DONE_FROM_FLOOR CAN_BE_DONE_IN_DARK CAN_BE_DONE_WHILE_WALKING CARPENTRY CHOPPING_BLOCK CHURN_BUCKET COFFEE_MACHINE COOKING DOME_KILN DRY_LEATHER_LARGE DRY_LEATHER_MEDIUM DRY_LEATHER_SMALL DRYING_RACK_GRAIN DRYING_RACK_HERB ELECTRICAL ENGINEER ENTITY_RECIPE FARMING FISHING FORGE FUEL_CHARCOAL FURNACE FURNITURE GLASSMAKING GRINDSTONE HAND_PRESS HEALTH HECKLING IN_HAND_CRAFT KEY_DUPLICATOR KILN_LARGE KILN_SMALL MASONRY METAL_BANDSAW OUTDOORS PACKING POTTERY POTTERY_BENCH POTTERY_WHEEL PRIMITIVE_FORGE PRIMITIVE_FURNACE REMOVE_FLESH REMOVE_FUR REMOVE_RESULT_ITEMS RIGHT_CLICK_ONLY RIPPLING SCUTCHING SPINNING_WHEEL STANDING_DRILL_PRESS STONE_MILL STONE_QUERN SURVIVAL SURVIVALIST TAN_LEATHER TOASTER TRAPPER WEAVING WELDING WOOD_CHARCOAL
zombie.scripting.objects.CullFace - BACK FRONT NONE
zombie.scripting.objects.CustomContextMenu - CHEW DRINK EAT SMOKE SNIFF TAKE
zombie.scripting.objects.DamageCategory - SLASH
zombie.scripting.objects.DigType 72 HOE PICK_AXE SHOVEL TROWEL
zombie.scripting.objects.EatType - BLEACH_BOTTLE BOTTLE BOURBON BUCKET CANDRINK CIGARETTES EAT_BOX EAT_OFF_STICK EAT_SMALL GLUG_FOOD BOWL_TWO_HANDS FORCED_TWO_HANDS PIPE PIZZA PLATE POPCAN POT SAUCEPAN SNIFF TEACUP
zombie.scripting.objects.EntityCategory - BARRICADES BLACKSMITHING CARPENTRY DEBUG FARMING FURNITURE MASONRY MISCELLANEOUS OUTDOORS POTTERY WELDING WALL_COVERING
zombie.scripting.objects.FaceType - N E S W SINGLE W_OPEN N_OPEN
zombie.scripting.objects.FoodType - BACON BEAN BEEF BERRY BREAD CANDY CAT_FOOD CHEESE CHOCOLATE CITRUS COCOA COFFEE DOG_FOOD DRESSING EGG FISH FRUITS GAME GREENS HERB HOT_PEPPER INSECT JUICE MEAT MILK MUSHROOM NO_EXPLICIT NUT OIL PASTA POULTRY RICE ROE SAUSAGE SEAFOOD SEED STOCK SUGAR TEA THICKENER VEGETABLE VEGETABLES VENISON
zombie.scripting.objects.ItemDisplayCategory - ACCESSORY AMMO ANIMAL ANIMAL_PART ANIMAL_PART_WEAPON APPEARANCE BADGER BAG BANDAGE BEAR BEAVER BROKEN_WEAPON BUG BUNNY CAMPING CARTOGRAPHY CLOTHING COMMUNICATIONS CONTAINER COOKING COOKING_WEAPON CORPSE DOG DUCK EARS ELECTRONICS ENTERTAINMENT EXPLOSIVES EYE FIRE_SOURCE FIRST_AID FIRST_AID_WEAPON FISHING FISHING_WEAPON FOOD FOX FROG FURNITURE GARDENING GARDENING_WEAPON GENERIC GOBLIN HEDGEHOG HIDDEN HOUSEHOLD HOUSEHOLD_WEAPON INSTRUMENT INSTRUMENT_WEAPON JUNK JUNK_WEAPON LIGHT_SOURCE LITERATURE MALE_BODY MATERIAL MATERIAL_WEAPON MEMENTO MOLE PAINT PROTECTIVE_GEAR RACCOON RECIPE_RESOURCE SECURITY SKILL_BOOK SPIDER SPORTS SPORTS_WEAPON SQUIRREL TAIL TEDDY_BEAR TOOL TOOL_WEAPON TRAPPING VEHICLE_MAINTENANCE VEHICLE_MAINTENANCE_WEAPON WATER WATER_CONTAINER WEAPON WEAPON_CRAFTED WEAPON_IMPROVISED WEAPON_PART WOUND ZED_DMG
zombie.scripting.objects.ItemFabricType - COTTON DENIM LEATHER
zombie.scripting.objects.ModelAttachmentId - WORLD HEAD HEAD_HAT BOWTIE BIP01_PROP2 BIP01_PROP1 KNIFE_SHOULDER MUZZLE
zombie.scripting.objects.PourType - BOWL BUCKET KETTLE MUG POT SAUCE_PAN WATERING_CAN
zombie.scripting.objects.ReadType - BOOK NEWSPAPER PHOTO
zombie.scripting.objects.Recipe$LuaCall - LuaAttributes LuaTest LuaCreate LuaGrab LuaCanPerform LuaGiveXP
zombie.scripting.objects.SignType - SIGN_SKULL SIGN_RIGHTARROW SIGN_LEFTARROW SIGN_DOWNARROW SIGN_UPARROW
zombie.scripting.objects.SoundCategory - ANIMALS AUTO GENERAL ITEM META MUSIC OBJECT PLAYER UI VEHICLE WORLD ZOMBIE
zombie.scripting.objects.SoundMasters - AMBIENT MUSIC VEHICLE_ENGINE
zombie.scripting.objects.SwingAnim - BAT HANDGUN HEAVY RIFLE SHOVE SPEAR STAB STONE THROW
zombie.scripting.objects.VehicleArea - ANIMAL_ENTRY ENGINE GAS_TANK LEFT_SIREN RIGHT_SIREN SEAT_FRONT_LEFT SEAT_FRONT_RIGHT SEAT_MIDDLE_LEFT SEAT_MIDDLE_RIGHT SEAT_REAR_LEFT SEAT_REAR_RIGHT TIRE_FRONT_LEFT TIRE_FRONT_RIGHT TIRE_REAR_LEFT TIRE_REAR_RIGHT TRAILER_ANIMAL_FOOD TRUCK_BED
zombie.scripting.objects.VehicleAttachment - TRAILER TRAILERFRONT
zombie.scripting.objects.VehicleCategory - BODYWORK BRAKES DOOR ENGINE GASTANK LIGHTS NODISPLAY SEAT SUSPENSION TIRE
zombie.scripting.objects.VehicleEngineRpmType - FIREBIRD VAN
zombie.scripting.objects.VehicleItemEquip - PRIMARY SECONDARY
zombie.scripting.objects.VehicleMechanicArea - BACK ENGINE INTERIOR LEFT RIGHT UNDER
zombie.scripting.objects.VehiclePart - BATTERY BRAKE BRAKE_FRONT_LEFT BRAKE_FRONT_RIGHT BRAKE_REAR_LEFT BRAKE_REAR_RIGHT DOOR DOOR_FRONT_LEFT DOOR_FRONT_RIGHT DOOR_MIDDLE_LEFT DOOR_MIDDLE_RIGHT DOOR_REAR DOOR_REAR_LEFT DOOR_REAR_RIGHT ENGINE ENGINE_DOOR GAS_TANK GLOVE_BOX HEADLIGHT HEADLIGHT_LEFT HEADLIGHT_REAR_LEFT HEADLIGHT_REAR_RIGHT HEADLIGHT_RIGHT HEATER HOOD_ORNAMENT LIGHTBAR MUFFLER PASSENGER_COMPARTMENT RADIO SEAT SEAT_FRONT_LEFT SEAT_FRONT_RIGHT SEAT_MIDDLE_LEFT SEAT_MIDDLE_RIGHT SEAT_REAR SEAT_REAR_LEFT SEAT_REAR_RIGHT SUSPENSION SUSPENSION_FRONT_LEFT SUSPENSION_FRONT_RIGHT SUSPENSION_REAR_LEFT SUSPENSION_REAR_RIGHT TEST_PART_1 TIRE TIRE_FRONT_LEFT TIRE_FRONT_RIGHT TIRE_REAR_LEFT TIRE_REAR_RIGHT TRAILER_ANIMAL_EGGS TRAILER_ANIMAL_FOOD TRAILER_TRUNK TRUCK_BED TRUCK_BED_OPEN TRUNK_DOOR TRUNK_DOOR_OPENED WINDOW WINDOW_FRONT_LEFT WINDOW_FRONT_RIGHT WINDOW_MIDDLE_LEFT WINDOW_MIDDLE_RIGHT WINDOW_REAR_LEFT WINDOW_REAR_RIGHT WINDSHIELD WINDSHIELD_REAR
zombie.scripting.objects.VehiclePassenger - ALL FRONT_LEFT FRONT_RIGHT MIDDLE_LEFT MIDDLE_RIGHT REAR_LEFT REAR_RIGHT
zombie.scripting.objects.VehiclePosition - OUTSIDE INSIDE OUTSIDE2
zombie.scripting.objects.VehicleSwitchSeat - FRONT_LEFT FRONT_RIGHT MIDDLE_LEFT MIDDLE_RIGHT REAR_LEFT REAR_RIGHT
zombie.scripting.objects.VehicleTable - HEADLIGHT INSTALL UNINSTALL
zombie.scripting.objects.VehicleWheel - REAR_LEFT REAR_RIGHT FRONT_RIGHT FRONT_LEFT
zombie.scripting.objects.WallCoveringType 54 PAINT_THUMP PAINT_SIGN PLASTER WALLPAPER
zombie.scripting.ui.TextAlign 56 Left Center Right
zombie.scripting.ui.VectorPosAlign 55 None TopLeft TopMiddle TopRight CenterLeft CenterMiddle CenterRight BottomLeft BottomMiddle BottomRight
zombie.scripting.ui.XuiAutoApply 57 No Always IfSet IfSetAndKeyExists Forbidden
zombie.scripting.ui.XuiScriptType 58 Layout Style DefaultStyle Reference
zombie.scripting.ui.XuiVarType 59 Function String StringList TranslateString Integer Double Float Boolean FontType VectorPosAlign TextAlign Color Unit Vector Texture
zombie.statistics.StatisticCategory - General Combat Exploration Health Wellness Skill Perks Traits Travel Items Survival Vehicle PVP Events Undefined
zombie.statistics.StatisticType - Player Zombie World Server Undefined
zombie.tileDepth.TileDepthMapManager$TileDepthPreset - Floor WDoorFrame NDoorFrame WWall NWall NWWall SEWall Max
zombie.tileDepth.TileGeometryFile$Plane - XY XZ YZ
zombie.tileDepth.TileSeamManager$Tiles - FloorSouth FloorEast WallSouth WallEast FloorSouthOneThird FloorEastOneThird FloorSouthTwoThirds FloorEastTwoThirds
zombie.ui.ScreenFader$Stage - StartFadeToBlack UpdateFadeToBlack Hold StartFadeFromBlack UpdateFadeFromBlack
zombie.ui.TextDrawHorizontal - Left Center Right
zombie.ui.TutorialManager$Stage - getBelt RipSheet Apply FindShed getShedItems EquipHammer BoardUpHouse FindFood InHouseFood KillZombie StockUp ExploreHouse BreakBarricade getSoupIngredients MakeSoupPot LightStove Distraction InvestigateSound Alarm Mouseover Escape ShouldBeOk
zombie.ui.UIFont 61 Small Medium Large Massive MainMenu1 MainMenu2 Cred1 Cred2 NewSmall NewMedium NewLarge Code CodeSmall CodeMedium CodeLarge MediumNew AutoNormSmall AutoNormMedium AutoNormLarge Dialogue Intro Handwritten DebugConsole Title SdfRegular SdfBold SdfItalic SdfBoldItalic SdfOldRegular SdfOldBold SdfOldItalic SdfOldBoldItalic SdfRobertoSans SdfCaveat
zombie.util.AddCoopPlayer$Stage - SendCoopConnect ReceiveCoopConnect Init ReceiveClientConnect StartMapLoading CheckMapLoading SendPlayerConnect ReceivePlayerConnect AddToWorld Finished
zombie.util.io.BitHeader$HeaderSize - Byte Short Integer Long
zombie.vehicles.BaseVehicle$Authorization - Server LocalCollide RemoteCollide Local Remote
zombie.vehicles.BaseVehicle$engineStateTypes - Idle Starting RetryingStarting StartingSuccess StartingFailed Running Stalling ShuttingDown
zombie.vehicles.ClipperOffset$EndType - Polygon Joined Butt Square Round
zombie.vehicles.ClipperOffset$JoinType - Square Bevel Round Miter
zombie.vehicles.SurroundVehicle$PositionSide - Front Rear Left Right
zombie.vehicles.TransmissionNumber - R N Speed1 Speed2 Speed3 Speed4 Speed5 Speed6 Speed7 Speed8
zombie.vehicles.UI3DScene$Axis - None X Y Z XY XZ YZ
zombie.vehicles.UI3DScene$GridPlane - XY XZ YZ
zombie.vehicles.UI3DScene$TransformMode - Global Local
zombie.vehicles.UI3DScene$View - Left Right Top Bottom Front Back UserDefined
zombie.vehicles.VehicleAlarmEvent - ACTIVATED DEACTIVATED LIGHTS_ON LIGHTS_OFF
zombie.vehicles.VehicleEngineStateChangeReason - EngineConditionLow EngineNotWorking EngineQualityLow NoPower OutOfFuel ScriptReloaded TurnedOff
zombie.worldMap.ImagePyramid$TextureState - Init Loading Cancelled Ready
zombie.worldMap.WorldMapGeometry$PolygonHit - OnEdge Inside Outside
zombie.worldMap.WorldMapGeometry$Type - LineString Point Polygon
zombie.worldMap.styles.WorldMapStyleLayer$TextureScaling - IsoGridSquare ScreenPixel
zombie.worldMap.symbols.WorldMapSymbols$WorldMapSymbolType - Text Texture
"#;
