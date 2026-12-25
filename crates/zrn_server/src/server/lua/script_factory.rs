//! Script-local values have no ownership, placement or publication path.
//! Positive IDs are reserved for the host. Unknown and randomized creations
//! must go through the host factory with its full provenance and callbacks.
use super::{ChunkMode, Lua, Projection, Table, inventory};
use std::sync::Arc;

// Raw constructors use the existing negative-ID preview arena. These are
// private value callbacks. The Lua owner controls identity and write access.
fn item_leaf_accessors(lua: &Lua) -> mlua::Result<Table> {
    use mlua::ObjectLike;
    fn read<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &Lua, target: &Table, name: &str, getter: fn(&T) -> T,
    ) -> mlua::Result<()> {
        target.raw_set(name, lua.create_function(move |_, old: T| Ok(getter(&old)))?)
    }
    fn write<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &Lua, target: &Table, name: &str, setter: fn(&mut T, T),
    ) -> mlua::Result<()> {
        target.raw_set(name, lua.create_function(move |_, (mut old, new): (T,T)| {
            setter(&mut old, new);
            Ok(old)
        })?)
    }
    // For a pure slot move the only possible identities are previous and
    // incoming. Return the Lua object itself, including its original bytes.
    fn read_ref<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &Lua, target: &Table, name: &str, getter: fn(&Option<()>) -> Option<()>,
    ) -> mlua::Result<()> {
        target.raw_set(name, lua.create_function(move |_, old: Option<T>| {
            Ok(getter(&old.as_ref().map(|_| ())).and(old))
        })?)
    }
    fn write_ref<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &Lua, target: &Table, name: &str, setter: fn(&mut Option<bool>, Option<bool>),
    ) -> mlua::Result<()> {
        target.raw_set(name, lua.create_function(move |_, (old, new): (Option<T>, Option<T>)| {
            let mut handle = old.as_ref().map(|_| false);
            setter(&mut handle, new.as_ref().map(|_| true));
            Ok(handle.and_then(|incoming| if incoming { new } else { old }))
        })?)
    }
    let out = lua.create_table()?;
    let base = lua.create_table()?;
    let leaf = lua.create_table()?;
    let part = lua.create_table()?;
    read::<bool>(lua, &base, "canBeRemote", crate::native_methods::migrated_cf158fc2d6184dd8e6e9)?;
    read::<i32>(lua, &base, "getCurrentAmmoCount", crate::native_methods::migrated_c853e8885848b8241a72)?;
    read_ref::<Table>(lua, &base, "getGunType", crate::native_methods::migrated_96cd237b66426e1a6627)?;
    read_ref::<Table>(lua, &base, "getAmmoType", crate::native_methods::migrated_a1ec7cd812985e81dcf3)?;
    read::<i32>(lua, &base, "getMaxAmmo", crate::native_methods::migrated_eca703766bc7e5067689)?;
    read::<i32>(lua, &base, "getRemoteControlID", crate::native_methods::migrated_6e5966babaeae3d90c40)?;
    read::<i32>(lua, &base, "getRemoteRange", crate::native_methods::migrated_6a4464e050b93eac1f90)?;
    read::<bool>(lua, &base, "isRemoteController", crate::native_methods::migrated_d2b192b500775a33bead)?;
    write::<bool>(lua, &base, "setCanBeRemote", crate::native_methods::migrated_15083e54cd23d38c13e3)?;
    write::<i32>(lua, &base, "setCurrentAmmoCount", crate::native_methods::migrated_a7c9ca25f438f2fb2257)?;
    write::<i32>(lua, &base, "setMaxAmmo", crate::native_methods::migrated_70352a0339daa656c03e)?;
    write::<i32>(lua, &base, "setRemoteControlID", crate::native_methods::migrated_ed5666d294d973e3c23a)?;
    write_ref::<Table>(lua, &base, "setAmmoType", crate::native_methods::migrated_e7244c9599f73b12dd32)?;
    write::<bool>(lua, &base, "setRemoteController", crate::native_methods::migrated_cef29e0812847e5bb10f)?;
    write::<i32>(lua, &base, "setRemoteRange", crate::native_methods::migrated_1ca97663479d70f1ee3f)?;
    read::<bool>(lua, &leaf, "canBePlaced", crate::native_methods::migrated_83ada8ed905af5cc22c0)?;
    read_ref::<Table>(lua, &leaf, "getActiveLight", crate::native_methods::migrated_0348fe78cc065d5690b8)?;
    read_ref::<Table>(lua, &leaf, "getActiveSight", crate::native_methods::migrated_29fce0a09e5bd4e182f5)?;
    read::<i32>(lua, &leaf, "getAimingPerkCritModifier", crate::native_methods::migrated_aabd4756fda0224274de)?;
    read::<f32>(lua, &leaf, "getAimingPerkHitChanceModifier", crate::native_methods::migrated_80585a4c12a10209da13)?;
    read::<f32>(lua, &leaf, "getAimingPerkMinAngleModifier", crate::native_methods::migrated_1edeee02ea8c41f44534)?;
    read::<f32>(lua, &leaf, "getAimingPerkRangeModifier", crate::native_methods::migrated_3bd9c695c8ab7fbf9151)?;
    read::<i32>(lua, &leaf, "getAimingTime", crate::native_methods::migrated_00363862ffd556ed1534)?;
    read_ref::<Table>(lua, &leaf, "getAllWeaponParts", crate::native_methods::migrated_fe52f9806f01ac15554d)?;
    read_ref::<mlua::String>(lua, &leaf, "getAmmoBox", crate::native_methods::migrated_995768e6765aaa08d80b)?;
    read::<i32>(lua, &leaf, "getAmmoPerShoot", crate::native_methods::migrated_bc696c0b209a9d8be4fa)?;
    read::<f32>(lua, &leaf, "getBaseSpeed", crate::native_methods::migrated_2d3fe785507a98ecdc88)?;
    read::<f32>(lua, &leaf, "getBloodLevel", crate::native_methods::migrated_512b273a3b0b0ec19506)?;
    read_ref::<mlua::String>(lua, &leaf, "getBulletOutSound", crate::native_methods::migrated_040f14c7ee65d558a9bf)?;
    read_ref::<mlua::String>(lua, &leaf, "getClickSound", crate::native_methods::migrated_28a6c9f960968696c1cd)?;
    read::<i32>(lua, &leaf, "getClipSize", crate::native_methods::migrated_eb9fc77d3df9bd9412b1)?;
    read::<i32>(lua, &leaf, "getConditionLowerChance", crate::native_methods::migrated_f69febc41524826bd077)?;
    read::<f32>(lua, &leaf, "getCyclicRateMultiplier", crate::native_methods::migrated_1b5bd1ec5e1fb76f66e3)?;
    read_ref::<mlua::String>(lua, &leaf, "getDamageCategory", crate::native_methods::migrated_2f6657acce127da1ba57)?;
    read::<f32>(lua, &leaf, "getDoSwingBeforeImpact", crate::native_methods::migrated_647f867fc03f5f330168)?;
    read_ref::<mlua::String>(lua, &leaf, "getDoorHitSound", crate::native_methods::migrated_c8206a41e2e755c5b297)?;
    read::<f32>(lua, &leaf, "getEnduranceMod", crate::native_methods::migrated_25143ba95a1a91f4ed35)?;
    read::<i32>(lua, &leaf, "getExplosionDuration", crate::native_methods::migrated_f829c81a4beaf4a6ce9d)?;
    read::<i32>(lua, &leaf, "getExplosionPower", crate::native_methods::migrated_b3d9717f6e327f98c809)?;
    read::<i32>(lua, &leaf, "getExplosionRange", crate::native_methods::migrated_41c238466a174ba52d13)?;
    read::<i32>(lua, &leaf, "getExplosionTimer", crate::native_methods::migrated_4a63c98687d26b70e3da)?;
    read::<f32>(lua, &leaf, "getExtraDamage", crate::native_methods::migrated_bcbf2d2478c53c520b2f)?;
    read_ref::<mlua::String>(lua, &leaf, "getFireMode", crate::native_methods::migrated_e577839bbc08373a4e10)?;
    read_ref::<Table>(lua, &leaf, "getFireModePossibilities", crate::native_methods::migrated_f8af390e05b3465871fb)?;
    read::<i32>(lua, &leaf, "getFireRange", crate::native_methods::migrated_d5f2c60709dd162f2e5e)?;
    read::<i32>(lua, &leaf, "getFireStartingChance", crate::native_methods::migrated_299de5d015273bc13ec9)?;
    read::<i32>(lua, &leaf, "getFireStartingEnergy", crate::native_methods::migrated_af17112c992b1a430aca)?;
    read::<i32>(lua, &leaf, "getHitChance", crate::native_methods::migrated_7ff0a21a68a1e9a5e341)?;
    read_ref::<mlua::String>(lua, &leaf, "getHitFloorSound", crate::native_methods::migrated_78b69c26694547325636)?;
    read_ref::<mlua::String>(lua, &leaf, "getImpactSound", crate::native_methods::migrated_8a3c3f1d4288e137fabd)?;
    read::<f32>(lua, &leaf, "getJamGunChance", crate::native_methods::migrated_ecba3c160b5aea1ed512)?;
    read::<f32>(lua, &leaf, "getKnockdownMod", crate::native_methods::migrated_dad49739f2a20f755081)?;
    read_ref::<mlua::String>(lua, &leaf, "getMagazineType", crate::native_methods::migrated_b8dd7dac7f2f8adc4cbf)?;
    read::<f32>(lua, &leaf, "getMaxAngle", crate::native_methods::migrated_4a90b0603afa497bf2d1)?;
    read::<i32>(lua, &leaf, "getMaxHitCount", crate::native_methods::migrated_33e3e9fe98a330a688d0)?;
    read::<f32>(lua, &leaf, "getMaxRange", crate::native_methods::migrated_aff9e548e76001d8ec96)?;
    read::<f32>(lua, &leaf, "getMaxSightRange", crate::native_methods::migrated_4f72013dfd272d95c357)?;
    read::<f32>(lua, &leaf, "getMinAngle", crate::native_methods::migrated_530e5fc4acadb2c0e320)?;
    read::<f32>(lua, &leaf, "getMinDamage", crate::native_methods::migrated_124429b05e97a3926672)?;
    read::<f32>(lua, &leaf, "getMinRange", crate::native_methods::migrated_09b5efeb9d1e0873a2de)?;
    read::<f32>(lua, &leaf, "getMinRangeRanged", crate::native_methods::migrated_dc4dbb1d915909929e18)?;
    read::<f32>(lua, &leaf, "getMinSightRange", crate::native_methods::migrated_f89f8944737db81490ea)?;
    read::<f32>(lua, &leaf, "getMinimumSwingTime", crate::native_methods::migrated_a9a68b80dadecf5de8e4)?;
    read_ref::<Table>(lua, &leaf, "getModelWeaponPart", crate::native_methods::migrated_be4aa104dec7ca68158d)?;
    read_ref::<Table>(lua, &leaf, "getMuzzleFlashModelKey", crate::native_methods::migrated_ef9e2c36d8bd0d6cb50c)?;
    read::<f32>(lua, &leaf, "getNoiseFactor", crate::native_methods::migrated_878f88d4f18c837e4deb)?;
    read::<i32>(lua, &leaf, "getNoiseRange", crate::native_methods::migrated_dea6e143982e090744d6)?;
    read_ref::<mlua::String>(lua, &leaf, "getOriginalWeaponSprite", crate::native_methods::migrated_b0232e28610a3fa65347)?;
    read::<f32>(lua, &leaf, "getOtherBoost", crate::native_methods::migrated_512ccc8c0d3793a156c1)?;
    read_ref::<mlua::String>(lua, &leaf, "getPhysicsObject", crate::native_methods::migrated_9ba4866b2fda86a9923f)?;
    read_ref::<mlua::String>(lua, &leaf, "getPlacedSprite", crate::native_methods::migrated_3db0475970a3f1464c17)?;
    read::<i32>(lua, &leaf, "getProjectileCount", crate::native_methods::migrated_838c058f911a74a502b6)?;
    read::<f32>(lua, &leaf, "getProjectileSpread", crate::native_methods::migrated_1aafd9a4537e7301a7be)?;
    read::<f32>(lua, &leaf, "getProjectileWeightCenter", crate::native_methods::migrated_26d007a28a2a640df5d8)?;
    read::<f32>(lua, &leaf, "getPushBackMod", crate::native_methods::migrated_1e6786695220e306e4f8)?;
    read_ref::<mlua::String>(lua, &leaf, "getRackSound", crate::native_methods::migrated_799b13851fcc1596cae5)?;
    read::<i32>(lua, &leaf, "getRecoilDelay", crate::native_methods::migrated_5393e65a5c8ddb929a03)?;
    read::<i32>(lua, &leaf, "getReloadTime", crate::native_methods::migrated_5b626e5223f1b07d6fa6)?;
    read_ref::<mlua::String>(lua, &leaf, "getRunAnim", crate::native_methods::migrated_1ea87c75d132c60a6c4f)?;
    read::<i32>(lua, &leaf, "getSensorRange", crate::native_methods::migrated_d364b4518ae142ae7ffb)?;
    read_ref::<mlua::String>(lua, &leaf, "getShellFallSound", crate::native_methods::migrated_f4561d20430518b634b4)?;
    read::<i32>(lua, &leaf, "getSmokeRange", crate::native_methods::migrated_66f376b4ca243a2ef1f5)?;
    read::<f32>(lua, &leaf, "getSoundGain", crate::native_methods::migrated_71e21443d26ac4f26ff6)?;
    read::<i32>(lua, &leaf, "getSoundRadius", crate::native_methods::migrated_f89421c463790b7bfb19)?;
    read::<i32>(lua, &leaf, "getSoundVolume", crate::native_methods::migrated_3fbd8006d02305e8094f)?;
    read::<i32>(lua, &leaf, "getSpentRoundCount", crate::native_methods::migrated_6b8cec250cf46388be3b)?;
    read::<i32>(lua, &leaf, "getSplatNumber", crate::native_methods::migrated_b6145267da5121bc648a)?;
    read::<f32>(lua, &leaf, "getSplatSize", crate::native_methods::migrated_6c5cae90bd243c86d12a)?;
    read_ref::<mlua::String>(lua, &leaf, "getSubCategory", crate::native_methods::migrated_217e8fd03c83a7b3dbb0)?;
    read_ref::<mlua::String>(lua, &leaf, "getSwingSound", crate::native_methods::migrated_b92299d83a7f3f275187)?;
    read::<f32>(lua, &leaf, "getSwingTime", crate::native_methods::migrated_4441329c00ddc34914ea)?;
    read::<f32>(lua, &leaf, "getToHitModifier", crate::native_methods::migrated_58efbf88d25f6f4e7c60)?;
    read::<i32>(lua, &leaf, "getTriggerExplosionTimer", crate::native_methods::migrated_5008b5de43726b03e235)?;
    read_ref::<Table>(lua, &leaf, "getWeaponSpritesByIndex", crate::native_methods::migrated_d27d9dc9f1c90dce61bf)?;
    read_ref::<Table>(lua, &leaf, "getWeaponReloadType", crate::native_methods::migrated_d6424b77de7a4d371cf7)?;
    read_ref::<mlua::String>(lua, &leaf, "getZombieHitSound", crate::native_methods::migrated_2fd494a58d530ae220b5)?;
    read::<bool>(lua, &leaf, "haveChamber", crate::native_methods::migrated_479a19cd3b4a4707d839)?;
    read::<bool>(lua, &leaf, "isAimedFirearm", crate::native_methods::migrated_c2a0c6a2f38cf244041a)?;
    read::<bool>(lua, &leaf, "isAimedHandWeapon", crate::native_methods::migrated_1ab8f5e82babedbc8cac)?;
    read::<bool>(lua, &leaf, "isAlwaysKnockdown", crate::native_methods::migrated_1384acfb80e52298771f)?;
    read::<bool>(lua, &leaf, "isAngleFalloff", crate::native_methods::migrated_78488a4888e0418cf25b)?;
    read::<bool>(lua, &leaf, "isCanBarracade", crate::native_methods::migrated_b83f74fa4808847488e5)?;
    read::<bool>(lua, &leaf, "isCantAttackWithLowestEndurance", crate::native_methods::migrated_ace5bb82af191ee9a45f)?;
    read::<bool>(lua, &leaf, "isContainsClip", crate::native_methods::migrated_c5617584a8eaf90916a0)?;
    read::<bool>(lua, &leaf, "isDamageMakeHole", crate::native_methods::migrated_e1548dff7249c210ef40)?;
    read::<bool>(lua, &leaf, "isExplosive", crate::native_methods::migrated_9ab0b20de4efd493aaa5)?;
    read::<bool>(lua, &leaf, "isInsertAllBulletsReload", crate::native_methods::migrated_45e2786734b0ff2f70d2)?;
    read::<bool>(lua, &leaf, "isJammed", crate::native_methods::migrated_caf5ee4fa837b1e30e6a)?;
    read::<bool>(lua, &leaf, "isKnockBackOnNoDeath", crate::native_methods::migrated_fa3072dfb92ff5b04246)?;
    read::<bool>(lua, &leaf, "isMelee", crate::native_methods::migrated_98d0dd876b4b7a754e1d)?;
    read::<bool>(lua, &leaf, "isMultipleHitConditionAffected", crate::native_methods::migrated_96b65bfea36482c8b2ff)?;
    read::<bool>(lua, &leaf, "isOtherHandUse", crate::native_methods::migrated_106c20a16aa81c70c647)?;
    read::<bool>(lua, &leaf, "isPiercingBullets", crate::native_methods::migrated_39da6166ed7294e0143a)?;
    read::<bool>(lua, &leaf, "isRackAfterShoot", crate::native_methods::migrated_bf03cbdb129ed4e08380)?;
    read::<bool>(lua, &leaf, "isRangeFalloff", crate::native_methods::migrated_06e3020da97802f80404)?;
    read::<bool>(lua, &leaf, "isRanged", crate::native_methods::migrated_c746cfec937e606f9344)?;
    read::<bool>(lua, &leaf, "isRoundChambered", crate::native_methods::migrated_547cb15ddb5ef54a354b)?;
    read::<bool>(lua, &leaf, "isShareEndurance", crate::native_methods::migrated_9fb1b7177b97621c16b8)?;
    read::<bool>(lua, &leaf, "isSpentRoundChambered", crate::native_methods::migrated_770f560a04a8dc3ac507)?;
    read::<bool>(lua, &leaf, "isSplatBloodOnNoDeath", crate::native_methods::migrated_a4fbc43a53735bbe4f95)?;
    read::<bool>(lua, &leaf, "isUseEndurance", crate::native_methods::migrated_abd563b38dd9bf9b2486)?;
    read::<bool>(lua, &leaf, "isUseSelf", crate::native_methods::migrated_b1d05340e5c878ad9a9c)?;
    write_ref::<Table>(lua, &leaf, "setActiveLight", crate::native_methods::migrated_535321a04a2e841ea626)?;
    write_ref::<Table>(lua, &leaf, "setActiveSight", crate::native_methods::migrated_e82308f3fdb35d498ea8)?;
    write::<i32>(lua, &leaf, "setAimingPerkCritModifier", crate::native_methods::migrated_18931303a1d6a1fb4a69)?;
    write::<f32>(lua, &leaf, "setAimingPerkHitChanceModifier", crate::native_methods::migrated_870ec079af629af1ed0b)?;
    write::<f32>(lua, &leaf, "setAimingPerkMinAngleModifier", crate::native_methods::migrated_b13ab170003188d38a4f)?;
    write::<f32>(lua, &leaf, "setAimingPerkRangeModifier", crate::native_methods::migrated_fae48e99ed95e2637a6b)?;
    write::<i32>(lua, &leaf, "setAimingTime", crate::native_methods::migrated_46f83ea5f8ff21f6dba5)?;
    write::<bool>(lua, &leaf, "setAlwaysKnockdown", crate::native_methods::migrated_fd9609ed6ca0e9428390)?;
    write_ref::<mlua::String>(lua, &leaf, "setAmmoBox", crate::native_methods::migrated_d1882e952d73f8f71ba9)?;
    write_ref::<Table>(lua, &leaf, "setAttackTargetSquare", crate::native_methods::migrated_36da7422b98a7060618d)?;
    write::<i32>(lua, &leaf, "setAmmoPerShoot", crate::native_methods::migrated_c99a30d777bb0efcf60b)?;
    write::<bool>(lua, &leaf, "setAngleFalloff", crate::native_methods::migrated_e14fe87f34a38048bb7a)?;
    write::<f32>(lua, &leaf, "setBaseSpeed", crate::native_methods::migrated_2ad32b044e01dc748be3)?;
    write_ref::<mlua::String>(lua, &leaf, "setBulletOutSound", crate::native_methods::migrated_891f1c4d9464e2eec01a)?;
    write::<bool>(lua, &leaf, "setCanBarracade", crate::native_methods::migrated_feb7fbc3001cac9addde)?;
    write::<bool>(lua, &leaf, "setCanBePlaced", crate::native_methods::migrated_12873f943fd614ff4607)?;
    write::<bool>(lua, &leaf, "setCanBeReused", crate::native_methods::migrated_ccf5044e2ebfe0b71fbc)?;
    write::<bool>(lua, &leaf, "setCantAttackWithLowestEndurance", crate::native_methods::migrated_6e2817f64445353d46e8)?;
    write_ref::<mlua::String>(lua, &leaf, "setClickSound", crate::native_methods::migrated_b9db71257221fa4b9622)?;
    write::<i32>(lua, &leaf, "setClipSize", crate::native_methods::migrated_e23fd1d4fb1028e9a62e)?;
    write::<i32>(lua, &leaf, "setConditionLowerChance", crate::native_methods::migrated_e2b9ee8bf2901bd0a423)?;
    write::<f32>(lua, &leaf, "setCriticalChance", crate::native_methods::migrated_f0956e28c2cab9dc3f94)?;
    write::<f32>(lua, &leaf, "setCriticalDamageMultiplier", crate::native_methods::migrated_210b6cbdb1be8f80bc5a)?;
    write::<f32>(lua, &leaf, "setCyclicRateMultiplier", crate::native_methods::migrated_05dc98a7e0b82b0461c7)?;
    write_ref::<mlua::String>(lua, &leaf, "setDamageCategory", crate::native_methods::migrated_4f83fff8aca70f772d89)?;
    write::<bool>(lua, &leaf, "setDamageMakeHole", crate::native_methods::migrated_e9388ff49038ebac3b7b)?;
    write::<f32>(lua, &leaf, "setDoSwingBeforeImpact", crate::native_methods::migrated_b80dbd4c80871d2adbd4)?;
    write::<i32>(lua, &leaf, "setDoorDamage", crate::native_methods::migrated_131ba6bc04dfdaef136b)?;
    write_ref::<mlua::String>(lua, &leaf, "setDoorHitSound", crate::native_methods::migrated_3c5a699874d4856a31cd)?;
    write::<f32>(lua, &leaf, "setEnduranceMod", crate::native_methods::migrated_99405641c43b88320c5f)?;
    write::<i32>(lua, &leaf, "setExplosionDuration", crate::native_methods::migrated_a5bff7e753f7293ac41a)?;
    write::<i32>(lua, &leaf, "setExplosionPower", crate::native_methods::migrated_4562432795fa29aa1f87)?;
    write::<i32>(lua, &leaf, "setExplosionRange", crate::native_methods::migrated_a23bb55980692cf0f5e1)?;
    write::<i32>(lua, &leaf, "setExplosionTimer", crate::native_methods::migrated_753a99e9cb8f862705b3)?;
    write::<f32>(lua, &leaf, "setExtraDamage", crate::native_methods::migrated_d10ae74b8ffe2f029701)?;
    write_ref::<mlua::String>(lua, &leaf, "setFireMode", crate::native_methods::migrated_6d3052facd769391d33d)?;
    write_ref::<Table>(lua, &leaf, "setFireModePossibilities", crate::native_methods::migrated_f66b330384c7fc055eef)?;
    write::<i32>(lua, &leaf, "setFireRange", crate::native_methods::migrated_8c2980322a0b921fbd24)?;
    write::<i32>(lua, &leaf, "setFireStartingChance", crate::native_methods::migrated_2a08a29e936eae0c5c52)?;
    write::<i32>(lua, &leaf, "setFireStartingEnergy", crate::native_methods::migrated_39912f3f94240ead2e14)?;
    write::<bool>(lua, &leaf, "setHaveChamber", crate::native_methods::migrated_48e19307b2aa3ea42057)?;
    write::<i32>(lua, &leaf, "setHitChance", crate::native_methods::migrated_61cbba95dc424f85f9e9)?;
    write_ref::<mlua::String>(lua, &leaf, "setHitFloorSound", crate::native_methods::migrated_d2eebe532cd24c3d985a)?;
    write_ref::<mlua::String>(lua, &leaf, "setImpactSound", crate::native_methods::migrated_f87c79111e65e61714a1)?;
    write::<bool>(lua, &leaf, "setInsertAllBulletsReload", crate::native_methods::migrated_6479551068512427f262)?;
    write::<f32>(lua, &leaf, "setJamGunChance", crate::native_methods::migrated_d66aef1f06a329e63d01)?;
    write::<bool>(lua, &leaf, "setKnockBackOnNoDeath", crate::native_methods::migrated_65d3c95d7c757a490be1)?;
    write::<f32>(lua, &leaf, "setKnockdownMod", crate::native_methods::migrated_0ddbf8e552c793d5d308)?;
    write_ref::<mlua::String>(lua, &leaf, "setMagazineType", crate::native_methods::migrated_e0013df4aa9b124a9767)?;
    write::<f32>(lua, &leaf, "setMaxAngle", crate::native_methods::migrated_1592307361ffa32b40ac)?;
    write::<f32>(lua, &leaf, "setMaxDamage", crate::native_methods::migrated_c9542bb447f40d488a75)?;
    write::<i32>(lua, &leaf, "setMaxHitCount", crate::native_methods::migrated_af20cd40d8d356eef159)?;
    write::<f32>(lua, &leaf, "setMaxRange", crate::native_methods::migrated_6114bbbeb16233fadbd7)?;
    write::<f32>(lua, &leaf, "setMaxSightRange", crate::native_methods::migrated_123f01a27a4ca367eb7b)?;
    write::<f32>(lua, &leaf, "setMinAngle", crate::native_methods::migrated_3bf96f44dfbc8a689700)?;
    write::<f32>(lua, &leaf, "setMinDamage", crate::native_methods::migrated_b477ca9894a9485b7e62)?;
    write::<f32>(lua, &leaf, "setMinRange", crate::native_methods::migrated_71819760a544dfc015d7)?;
    write::<f32>(lua, &leaf, "setMinSightRange", crate::native_methods::migrated_a05a831180cb88acdcdd)?;
    write::<f32>(lua, &leaf, "setMinimumSwingTime", crate::native_methods::migrated_45b3df986abecd52afeb)?;
    write_ref::<Table>(lua, &leaf, "setMuzzleFlashModelKey", crate::native_methods::migrated_1b5df2aabf1cccc99429)?;
    write_ref::<Table>(lua, &leaf, "setModelWeaponPart", crate::native_methods::migrated_041c1b32e3c74964deed)?;
    write::<bool>(lua, &leaf, "setMultipleHitConditionAffected", crate::native_methods::migrated_1e99fe5e99df279dd39a)?;
    write::<f32>(lua, &leaf, "setNoiseFactor", crate::native_methods::migrated_731d7f8eb385ef57eccf)?;
    write::<i32>(lua, &leaf, "setNoiseRange", crate::native_methods::migrated_81493e51fa82c8de05e0)?;
    write_ref::<mlua::String>(lua, &leaf, "setOriginalWeaponSprite", crate::native_methods::migrated_6ab46ff616d2d5f2393a)?;
    write::<f32>(lua, &leaf, "setOtherBoost", crate::native_methods::migrated_e5a5f732d5371a474335)?;
    write::<bool>(lua, &leaf, "setOtherHandUse", crate::native_methods::migrated_a87342679ef13971f031)?;
    write_ref::<Table>(lua, &leaf, "setOtherHandRequire", crate::native_methods::migrated_edd15515ab5073eab956)?;
    write_ref::<mlua::String>(lua, &leaf, "setPhysicsObject", crate::native_methods::migrated_82acaa785841292dda99)?;
    write::<bool>(lua, &leaf, "setPiercingBullets", crate::native_methods::migrated_eb2606ff949e008a1eb3)?;
    write_ref::<mlua::String>(lua, &leaf, "setPlacedSprite", crate::native_methods::migrated_b06cee00da6b19f7c726)?;
    write::<i32>(lua, &leaf, "setProjectileCount", crate::native_methods::migrated_4cc2881f813ac0eb801b)?;
    write::<f32>(lua, &leaf, "setProjectileSpread", crate::native_methods::migrated_cc2d39b00f3f6395cbce)?;
    write::<f32>(lua, &leaf, "setProjectileWeightCenter", crate::native_methods::migrated_aaa3ee3b5e62b88d2224)?;
    write::<f32>(lua, &leaf, "setPushBackMod", crate::native_methods::migrated_5661025fe2347b83f7e8)?;
    write::<bool>(lua, &leaf, "setRackAfterShoot", crate::native_methods::migrated_5556195fd0c7f42101b1)?;
    write_ref::<mlua::String>(lua, &leaf, "setRackSound", crate::native_methods::migrated_8f780571e44215118573)?;
    write::<bool>(lua, &leaf, "setRangeFalloff", crate::native_methods::migrated_07b7b67d4818d211fd8a)?;
    write::<bool>(lua, &leaf, "setRanged", crate::native_methods::migrated_f055d38446a88bb52690)?;
    write::<i32>(lua, &leaf, "setRecoilDelay", crate::native_methods::migrated_d0cb58f19b30a8b12247)?;
    write::<i32>(lua, &leaf, "setReloadTime", crate::native_methods::migrated_d2c2f358e0da109d30be)?;
    write::<i32>(lua, &leaf, "setSensorRange", crate::native_methods::migrated_823e8b9d992de14abc84)?;
    write::<bool>(lua, &leaf, "setShareEndurance", crate::native_methods::migrated_9fa01ffbc9a5d14a8f0f)?;
    write_ref::<mlua::String>(lua, &leaf, "setShellFallSound", crate::native_methods::migrated_174e0a72bf9ac593fa7e)?;
    write::<i32>(lua, &leaf, "setSmokeRange", crate::native_methods::migrated_567a0c641907021318e0)?;
    write::<f32>(lua, &leaf, "setSoundGain", crate::native_methods::migrated_7a39deeb9ef60b9f24c8)?;
    write::<i32>(lua, &leaf, "setSoundRadius", crate::native_methods::migrated_36c54fa1512578e1098c)?;
    write::<i32>(lua, &leaf, "setSoundVolume", crate::native_methods::migrated_a0cb50e5546df266499b)?;
    write::<bool>(lua, &leaf, "setSplatBloodOnNoDeath", crate::native_methods::migrated_a8bdfaa61713b51bacd1)?;
    write::<i32>(lua, &leaf, "setSplatNumber", crate::native_methods::migrated_204bcb800a12c3056344)?;
    write_ref::<mlua::String>(lua, &leaf, "setSubCategory", crate::native_methods::migrated_134e9f21eff7995a3729)?;
    write_ref::<mlua::String>(lua, &leaf, "setSwingSound", crate::native_methods::migrated_1067e9b5397a56c689ee)?;
    write::<f32>(lua, &leaf, "setSwingTime", crate::native_methods::migrated_34748ba7058597d002db)?;
    write::<f32>(lua, &leaf, "setToHitModifier", crate::native_methods::migrated_6297591da1f5b7ef7240)?;
    write::<i32>(lua, &leaf, "setTreeDamage", crate::native_methods::migrated_848413a3ea548f829c97)?;
    write::<i32>(lua, &leaf, "setTriggerExplosionTimer", crate::native_methods::migrated_25088b27fe4ba5fa97e5)?;
    write::<bool>(lua, &leaf, "setUseEndurance", crate::native_methods::migrated_e99666b95b4759678a91)?;
    write::<bool>(lua, &leaf, "setUseSelf", crate::native_methods::migrated_9edfc3a6d34f60b60866)?;
    write_ref::<Table>(lua, &leaf, "setWeaponCategories", crate::native_methods::migrated_93b1b3ca02e95df9cd33)?;
    write::<f32>(lua, &leaf, "setWeaponLength", crate::native_methods::migrated_8cbf337e47381452c7b6)?;
    write_ref::<Table>(lua, &leaf, "setWeaponReloadType", crate::native_methods::migrated_bb7d5e7e4a186ed9eb77)?;
    write_ref::<mlua::String>(lua, &leaf, "setWeaponSprite", crate::native_methods::migrated_a46b2bfb52470451c3da)?;
    write_ref::<Table>(lua, &leaf, "setWeaponSpritesByIndex", crate::native_methods::migrated_5a91aabd027c1bae8a04)?;
    write_ref::<mlua::String>(lua, &leaf, "setZombieHitSound", crate::native_methods::migrated_96be07f070868fa17de9)?;
    read::<i32>(lua, &part, "getAimingTime", crate::native_methods::migrated_23270cf16f883f3f792b)?;
    read::<f32>(lua, &part, "getAngle", crate::native_methods::migrated_cac2bae62daa89299274)?;
    read::<i32>(lua, &part, "getClipSize", crate::native_methods::migrated_1f438160a7b0d12919a7)?;
    read::<f32>(lua, &part, "getDamage", crate::native_methods::migrated_ee2b27f365d346e5e51c)?;
    read::<i32>(lua, &part, "getHitChance", crate::native_methods::migrated_cce21e0a565a5734e02c)?;
    read::<f32>(lua, &part, "getLowLightBonus", crate::native_methods::migrated_7fa9bcd793c8e475f47a)?;
    read::<f32>(lua, &part, "getMaxRange", crate::native_methods::migrated_482d7a96935f4419241c)?;
    read::<f32>(lua, &part, "getMaxSightRange", crate::native_methods::migrated_17c80609ac14c6fe2ed4)?;
    read::<f32>(lua, &part, "getMinRangeRanged", crate::native_methods::migrated_9c7c7861f2c94f4885e1)?;
    read::<f32>(lua, &part, "getMinSightRange", crate::native_methods::migrated_ca8fca08edeaab734156)?;
    read_ref::<Table>(lua, &part, "getMountOn", crate::native_methods::migrated_750c14deb6b71daaeb83)?;
    read_ref::<mlua::String>(lua, &part, "getPartType", crate::native_methods::migrated_255a4e9b48ddb6c2a851)?;
    read::<f32>(lua, &part, "getRecoilDelay", crate::native_methods::migrated_53fe5087ffd4a894ccb0)?;
    read::<i32>(lua, &part, "getReloadTime", crate::native_methods::migrated_a3fea4af8521995d0f60)?;
    read::<f32>(lua, &part, "getSpreadModifier", crate::native_methods::migrated_f3f65c9237e18d047372)?;
    read::<f32>(lua, &part, "getWeightModifier", crate::native_methods::migrated_9f4c9b34eaf91caac668)?;
    write::<i32>(lua, &part, "setAimingTime", crate::native_methods::migrated_3e7b102fb9757bf2556b)?;
    write::<f32>(lua, &part, "setAngle", crate::native_methods::migrated_b8c32e44a30350e89f17)?;
    write_ref::<mlua::String>(lua, &part, "setCanAttachCallback", crate::native_methods::migrated_f98b5b165782ef2da071)?;
    write_ref::<mlua::String>(lua, &part, "setCanDetachCallback", crate::native_methods::migrated_328d40cc6df9e9798e04)?;
    write::<i32>(lua, &part, "setClipSize", crate::native_methods::migrated_91350d19b8cc1c8270c3)?;
    write::<f32>(lua, &part, "setDamage", crate::native_methods::migrated_324ed7b551e58e6fc298)?;
    write::<i32>(lua, &part, "setHitChance", crate::native_methods::migrated_9259e300f127bfbd24e9)?;
    write::<f32>(lua, &part, "setLowLightBonus", crate::native_methods::migrated_cc5bba2e95ae7754615e)?;
    write::<f32>(lua, &part, "setMaxRange", crate::native_methods::migrated_46e937994839dd60bee4)?;
    write::<f32>(lua, &part, "setMaxSightRange", crate::native_methods::migrated_871d04b7cc8f9531a551)?;
    write::<f32>(lua, &part, "setMinRangeRanged", crate::native_methods::migrated_d17a4bdba5472a85d5a3)?;
    write::<f32>(lua, &part, "setMinSightRange", crate::native_methods::migrated_b76e50b5b14a947d8f76)?;
    write_ref::<mlua::String>(lua, &part, "setOnAttachCallback", crate::native_methods::migrated_6080d4bb6a4126d9f7bb)?;
    write_ref::<mlua::String>(lua, &part, "setOnDetachCallback", crate::native_methods::migrated_2def4a5a23b54d5720c5)?;
    write_ref::<mlua::String>(lua, &part, "setPartType", crate::native_methods::migrated_32176aee75930b86fe0b)?;
    write::<f32>(lua, &part, "setRecoilDelay", crate::native_methods::migrated_8a9aedd4b47bf232849e)?;
    write::<i32>(lua, &part, "setReloadTime", crate::native_methods::migrated_29f6d5e813ecbd03bdc0)?;
    write::<f32>(lua, &part, "setSpreadModifier", crate::native_methods::migrated_05f30c25176b94ceba60)?;
    write::<f32>(lua, &part, "setUseDelta", crate::native_methods::migrated_1ba089db22cdc3998cf8)?;
    write::<f32>(lua, &part, "setWeightModifier", crate::native_methods::migrated_986f9eb3d9dce26ed74a)?;
    base.raw_set("IsWeapon", lua.create_function(|_, ()| Ok(crate::native_methods::migrated_65524cd08b6bab15565f())).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("IsWeapon", lua.create_function(|_, ()| Ok(crate::native_methods::migrated_011f5021e7ea91011fe3())).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("getAimingMod", lua.create_function(|_, ()| Ok(crate::native_methods::migrated_a65eebbecaaab9bd34ce())).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("isAimed", lua.create_function(|_, mut fields: Table| {
        crate::native_methods::migrated_2bff789318e80f5b0e9b(&mut fields, (), |f, _| f.raw_get("isAimedFirearm"),
            |f, _| f.raw_get("isAimedHandWeapon"))
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("usesExternalMagazine", lua.create_function(|_, mut owner: Table| {
        crate::native_methods::migrated_0ed91d1e6bb840ee013d(&mut owner, (), |o, _| {
            Ok(o.call_method::<Option<mlua::String>>("getMagazineType", ()).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.map(|_| ()))
        })
    })?)?;
    leaf.raw_set("isInstantExplosion", lua.create_function(|_, mut pair: (Table,Table)| {
        crate::native_methods::migrated_436cf32b24e26ccbe709(&mut pair, (), |p, _| p.0.raw_get("explosionTimer"),
            |p, _| p.0.raw_get("sensorRange"), |p, _| p.1.call_method("getRemoteControlID", ()),
            |p, _| p.1.call_method("canBeRemote", ()))
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("isReloadable", lua.create_function(|_, (mut owner, actor): (Table,Option<Table>)| {
        crate::native_methods::migrated_f0b24efea92e391be9b6(&mut owner, false, actor.map(|_| true),
            |o, _| o.call_method("isRanged", ()))
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("isSelectFire", lua.create_function(|_, mut value: Option<Table>| {
        crate::native_methods::migrated_e3baaf6b83c89e98006a(&mut value, false,
            |v, _| Ok(v.as_ref().map(|_| true)),
            |v, _| v.as_ref().ok_or_else(super::bad).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method("size", ()))
    })?)?;
    leaf.raw_set("setContainsClip", lua.create_function(|_, (fields, owner, value): (Table,Table,bool)| {
        crate::native_methods::migrated_947a64eafdc27e7f443b(&mut (fields,owner), (), value,
            |p, _| p.1.call_method("usesExternalMagazine", ()),
            |p, _, v| p.0.raw_set("containsClip", v))
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("setRoundChambered", lua.create_function(|_, (mut fields, value): (Table,bool)| {
        crate::native_methods::migrated_0ce8d3bb79f9bfeb3e9b(&mut fields, (), value, |f, _| f.raw_get("haveChamber"),
            |f, _, v| f.raw_set("roundChambered", v))
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    leaf.raw_set("setBloodLevel", lua.create_function(|_, (mut fields, value): (Table,f32)| {
        crate::native_methods::migrated_89555f8b02e7150b20b0(&mut fields, (), value,
            |_, a, b| Ok(if b.is_nan() { b } else { a.min(b) }),
            |_, a, b| Ok(if b.is_nan() { b } else if b == 0.0 { 0.0 } else { a.max(b) }),
            |f, _, v| f.raw_set("bloodLevel", v))
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    out.raw_set("base", base)?;
    out.raw_set("leaf", leaf)?;
    out.raw_set("onCreateArmorSchematic", lua.create_function(|_, (book, pool, assign): (Table, Table, mlua::Function)| {
        crate::native_methods::migrated_5e042e60b4bd15caf05f(&mut (book, pool), Some(false),
            |_| Ok(Some(true)),
            |owner, item, recipes, chance| {
                if item!=Some(false) || recipes!=Some(true) { return Err(super::bad()); }
                assign.call::<()>((owner.0.clone(), owner.1.clone(), chance))
            })
    })?)?;
    out.raw_set("onCreateBlacksmithToolsSchematic", lua.create_function(|_, (book, pool, assign): (Table, Table, mlua::Function)| {
        crate::native_methods::migrated_9f6b1c8963dabbc52a63(&mut (book, pool), Some(false),
            |_| Ok(Some(true)),
            |owner, item, recipes, chance| {
                if item!=Some(false) || recipes!=Some(true) { return Err(super::bad()); }
                assign.call::<()>((owner.0.clone(), owner.1.clone(), chance))
            })
    })?)?;
    out.raw_set("onCreateExplosivesSchematic", lua.create_function(|_, (book, pool, assign): (Table, Table, mlua::Function)| {
        crate::native_methods::migrated_63b5addac70fb941d2e2(&mut (book, pool), Some(false),
            |_| Ok(Some(true)),
            |owner, item, recipes, chance| {
                if item!=Some(false) || recipes!=Some(true) { return Err(super::bad()); }
                assign.call::<()>((owner.0.clone(), owner.1.clone(), chance))
            })
    })?)?;
    out.raw_set("onCreateMeleeWeaponSchematic", lua.create_function(|_, (book, pool, assign): (Table, Table, mlua::Function)| {
        crate::native_methods::migrated_db8342c194d4d6c75aaf(&mut (book, pool), Some(false),
            |_| Ok(Some(true)),
            |owner, item, recipes, chance| {
                if item!=Some(false) || recipes!=Some(true) { return Err(super::bad()); }
                assign.call::<()>((owner.0.clone(), owner.1.clone(), chance))
            })
    })?)?;
    out.raw_set("onCreateSurvivalSchematic", lua.create_function(|_, (book, pool, assign): (Table, Table, mlua::Function)| {
        crate::native_methods::migrated_bcde7f6753601ee2ef62(&mut (book, pool), Some(false),
            |_| Ok(Some(true)),
            |owner, item, recipes, chance| {
                if item!=Some(false) || recipes!=Some(true) { return Err(super::bad()); }
                assign.call::<()>((owner.0.clone(), owner.1.clone(), chance))
            })
    })?)?;
    out.raw_set("part", part)?;
    out.raw_set("matchesLeaf", lua.create_function(|_, (item, leaf, ignore): (Table,bool,bool)| {
        if ignore {
            crate::native_methods::migrated_1bb2b4503fb9efddbcd7(&mut (), Some(()), |_, _| Ok::<_,mlua::Error>(leaf))
        } else {
            crate::native_methods::migrated_1670861f6e7645c8246e(&mut (item,leaf), Some(()), |state, _| Ok(state.1),
                |state, _| state.0.call_method::<bool>("isBroken", ()))
        }
    }).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?)?;
    // Resolve referenced objects for one invocation. Two handles compare
    // equal precisely when the Lua tables are the same object in this VM.
    struct LeafView {
        refs: Vec<Table>,
        fields: Table,
        parent: Table,
        text: Option<mlua::String>,
    }
    impl LeafView {
        fn keep(&mut self, value: Option<Table>) -> Option<usize> {
            let v = value?;
            if let Some(i) = self.refs.iter().position(|x| x.to_pointer() == v.to_pointer()) {
                return Some(i);
            }
            self.refs.push(v);
            Some(self.refs.len()-1)
        }
        fn object(&self, id: Option<usize>) -> mlua::Result<&Table> {
            id.and_then(|i| self.refs.get(i)).ok_or_else(super::bad)
        }
        fn string(&mut self, value: Option<mlua::String>) -> Option<usize> {
            self.text = value;
            self.text.as_ref().map(|_| usize::MAX)
        }
    }
    let derived = lua.create_table()?;
    derived.raw_set("canBeActivated", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_3c58dda63cbce59710a8(&mut view, 0,
            |v, _| { let value = v.fields.raw_get("activeLight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h| v.parent.raw_get::<mlua::Function>("canBeActivated")?.call::<bool>(v.object(h)?.clone()),
            |v, h| v.object(h)?.call_method::<bool>("canBeActivated", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("canEmitLight", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_958db475eb8d533ab715(&mut view, 0,
            |v, _| { let value = v.fields.raw_get("activeLight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h| v.parent.raw_get::<mlua::Function>("canEmitLight")?.call::<bool>(v.object(h)?.clone()),
            |v, h| v.object(h)?.call_method::<bool>("canEmitLight", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getAllWeaponParts", lua.create_function(|_, (owner, fields, parent, other): (Table, Table, Table, Option<Table>)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let other = view.keep(other);
        let result = crate::native_methods::migrated_d9b95a02d7566e537baf(&mut view, 0, other,
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<()>("clear", ()),
            |v, _| { let value = v.fields.raw_get("attachmentList")?; Ok(v.keep(value)) },
            |v, h, src| v.object(h)?.call_method::<bool>("addAll", v.object(src)?.clone()),
        )?;
        result.map(|id| view.object(Some(id)).cloned()).transpose()
    })?)?;
    derived.raw_set("getCriticalChance", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_68e496e61b03c80e4a16(&mut view, 0,
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<bool>("hasSharpness", ()),
            |v, _| v.fields.raw_get::<f32>("criticalChance"),
            |v, h| v.object(h)?.call_method::<f32>("getSharpness", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getCriticalDamageMultiplier", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_a53c26b59a5c63c4e469(&mut view, 0,
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<bool>("hasSharpness", ()),
            |v, _| v.fields.raw_get::<f32>("criticalDamageMultiplier"),
            |v, h| v.object(h)?.call_method::<f32>("getSharpnessMultiplier", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getCurrentUsesFloat", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_50a9b2035132e24c1b2e(&mut view, 0,
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.raw_get::<i32>(7),
            |v, _| v.fields.raw_get::<f32>("useDelta"),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getDoorDamage", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_86c6b9d18960ae39becf(&mut view, 0,
            |v, _| v.fields.raw_get::<i32>("doorDamage"),
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<f32>("getSharpnessMultiplier", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getLightDistance", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_d279a80e3c932848181b(&mut view, 0,
            |v, _| { let value = v.fields.raw_get("activeLight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h| v.parent.raw_get::<mlua::Function>("getLightDistance")?.call::<i32>(v.object(h)?.clone()),
            |v, h| v.object(h)?.call_method::<i32>("getLightDistance", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getLightStrength", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_43ab24df8faac454e3bf(&mut view, 0,
            |v, _| { let value = v.fields.raw_get("activeLight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h| v.parent.raw_get::<mlua::Function>("getLightStrength")?.call::<f32>(v.object(h)?.clone()),
            |v, h| v.object(h)?.call_method::<f32>("getLightStrength", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getWeight", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_2c69d35efc3cea6b2ae0(&mut view, 0,
            crate::native_methods::HostVirtualHandWeaponGetActualWeightOpbcfd5db02f::new(|v: &mut LeafView, h: usize, ()| {
                v.object(Some(h))?.call_method::<f32>("getActualWeight", ())
            }),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(e))?;
        Ok(result)
    })?)?;
    derived.raw_set("getEffectiveWeight", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_8dfcade43792ef205180(&mut view, 0,
            crate::native_methods::HostVirtualHandWeaponGetWeightOp6eb00b1151::new(|_: &mut LeafView, _: usize| Ok(())),
            crate::native_methods::HostVirtualHandWeaponGetActualWeightOpbcfd5db02f::new(|v: &mut LeafView, h: usize, ()| v.object(Some(h))?.call_method::<f32>("getActualWeight", ())),
            crate::native_methods::HostStaticMathMaxOp844e3e347c::new(|_: &mut LeafView, (a, b): (f32, f32)| Ok(a.max(b))),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(e))?;
        Ok(result)
    })?)?;
    derived.raw_set("getWeaponPartWeightModifier", lua.create_function(|_, (owner, fields, parent, part): (Table, Table, Table, Option<Table>)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let part = view.keep(part);
        let result = crate::native_methods::migrated_717f92b8263ea2f7cbe2(&mut view, part,
            crate::native_methods::HostVirtualWeaponPartGetWeightModifierOp88f96afbd1::new(|v: &mut LeafView, h: usize, ()| v.object(Some(h))?.call_method::<f32>("getWeightModifier", ())),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(e))?;
        Ok(result)
    })?)?;
    derived.raw_set("getLowLightBonus", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_bc134087e305c1cedf7e(&mut view, 0,
            |v, _| { let value = v.fields.raw_get("activeSight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h| v.object(h)?.call_method::<f32>("getLowLightBonus", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getMaxDamage", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_8c25dae45b68ac24ade6(&mut view, 0,
            |v, _| v.fields.raw_get::<f32>("maxDamage"),
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<bool>("hasSharpness", ()),
            |v, h| v.object(h)?.call_method::<f32>("getMinDamage", ()),
            |v, h| v.object(h)?.call_method::<f32>("getSharpnessMultiplier", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getMaxRange", lua.create_function(|lua, (owner, fields, parent, other): (Table, Table, Table, Option<Table>)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let other = view.keep(other);
        let result = crate::native_methods::migrated_ea6605c3f5c5245272c7(&mut view, 0, other,
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<bool>("isRanged", ()),
            |v, _| v.fields.raw_get::<f32>("maxRange"),
            |v, h| v.object(h)?.call_method::<f32>("getAimingPerkRangeModifier", ()),
            |v| { let token = lua.globals().raw_get::<Table>("Perks")?.raw_get::<Table>("Aiming")?; Ok(v.keep(Some(token))) },
            |v, h, k| v.object(h)?.call_method::<i32>("getPerkLevel", v.object(k)?.clone()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getMaxUses", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_bee10ce786872d92e6f2(&mut view, 0,
            |v, _| v.fields.raw_get::<f32>("useDelta"),
            |_, x| Ok(x.floor()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getMinSightRange", lua.create_function(|lua, (owner, fields, parent, other): (Table, Table, Table, Option<Table>)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let other = view.keep(other);
        let result = crate::native_methods::migrated_3ae462dc5166102381e4(&mut view, 0, other,
            |v, _| { let value = v.fields.raw_get("activeSight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, _| v.fields.raw_get::<f32>("minSightRange"),
            |v| { let token = lua.globals().raw_get::<Table>("Perks")?.raw_get::<Table>("Aiming")?; Ok(v.keep(Some(token))) },
            |v, h, k| v.object(h)?.call_method::<i32>("getPerkLevel", v.object(k)?.clone()),
            |v, h| v.object(h)?.call_method::<f32>("getMinSightRange", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getRecoilDelay", lua.create_function(|lua, (owner, fields, parent, other): (Table, Table, Table, Option<Table>)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let other = view.keep(other);
        let result = crate::native_methods::migrated_7e12ca4f2626345b46c3(&mut view, 0, other,
            |v, _| v.fields.raw_get::<i32>("recoilDelay"),
            |v| { let token = lua.globals().raw_get::<Table>("Perks").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.raw_get::<Table>("Aiming")?; Ok(v.keep(Some(token))) },
            |v, h, k| v.object(h)?.call_method::<i32>("getPerkLevel", v.object(k)?.clone()),
            |v| { let token = lua.globals().raw_get::<Table>("Perks")?.raw_get::<Table>("Strength")?; Ok(v.keep(Some(token))) },
            |v, h| { let t = v.object(h)?.call_method::<Option<Table>>("getPrimaryHandItem", ())?; Ok(v.keep(t)) },
            |_, a, b| Ok(a.max(b)),
            |v, h| { let t = v.object(h)?.call_method::<Option<Table>>("getSecondaryHandItem", ())?; Ok(v.keep(t)) },
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getTreeDamage", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_8ee97e56a7e4fa22b326(&mut view, 0,
            |v, _| v.fields.raw_get::<i32>("treeDamage"),
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<f32>("getSharpnessMultiplier", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("getWeaponSprite", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_d62fb25095451c69802e(&mut view, 0,
            |v, h| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<i32>("getModelIndex", ()),
            |v, _| { let text = v.fields.raw_get("weaponSprite")?; Ok(v.string(text)) },
            |v, h| { let t = v.object(h)?.call_method::<Option<Table>>("getWeaponSpritesByIndex", ())?; Ok(v.keep(t)) },
            |v, h, i| {
                    let value = v.object(h)?.call_method::<mlua::Value>("get", i)?;
                    match value {
                        mlua::Value::Nil => Ok(None),
                        mlua::Value::String(t) => Ok(v.string(Some(t))),
                        _ => Err(super::bad()),
                    }
                },
            |v, h| if h==Some(usize::MAX) && v.text.is_some() { Ok(()) } else { Err(super::bad()) },
        )?;
        Ok(result.and(view.text))
    })?)?;
    derived.raw_set("isTorchCone", lua.create_function(|_, (owner, fields, parent): (Table, Table, Table)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_e0b51e27c985d25e8beb(&mut view, 0,
            |v, _| { let value = v.fields.raw_get("activeLight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h| v.parent.raw_get::<mlua::Function>("isTorchCone")?.call::<bool>(v.object(h)?.clone()),
            |v, h| v.object(h)?.call_method::<bool>("isTorchCone", ()),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("setActivated", lua.create_function(|_, (owner, fields, parent, other): (Table, Table, Table, bool)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_61fcd70219cb5f65de4a(&mut view, 0, other,
            |v, _| { let value = v.fields.raw_get("activeLight").map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?; Ok(v.keep(value)) },
            |v, h, x| v.parent.raw_get::<mlua::Function>("setActivated")?.call::<()>((v.object(h)?.clone(), x)),
            |v, h, x| v.object(h)?.call_method::<()>("setActivated", x),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("setCurrentUsesFloat", lua.create_function(|_, (owner, fields, parent, other): (Table, Table, Table, f32)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_7288158a61fb34e0e570(&mut view, 0, other,
            |_, x, a, b| Ok(x.clamp(a, b)),
            |v, _| v.fields.raw_get::<f32>("useDelta"),
            |_, x| Ok((f64::from(x) + 0.5).floor() as i32),
            |v, h, n| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.raw_set(7, n),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    derived.raw_set("setUsedDelta", lua.create_function(|_, (owner, fields, parent, other): (Table, Table, Table, f32)| {
        let mut view = LeafView { refs: vec![owner], fields, parent, text: None };
        let result = crate::native_methods::migrated_ebd171256d710544939a(&mut view, 0, other,
            |v, h, x| v.object(h).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?.call_method::<()>("setCurrentUsesFloat", x),
        ).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e))).map_err(|e| <mlua::Error as zrn_native_methods::ProjectionError>::from_access(zrn_native_methods::Fault::Access(e)))?;
        Ok(result)
    })?)?;
    out.raw_set("derived", derived)?;
    Ok(out)
}

pub(super) fn install(
    lua: &Lua, api: &Table, definitions: Arc<inventory::Definitions>,
) -> mlua::Result<()> {
    let animal_catalog = Arc::clone(&definitions);
    api.raw_set("decodeAnimalTail", lua.create_function(move |lua,
        (api, registry, item, validate_only, bytes, start, remaining):
            (Table, u16, i32, bool, Table, usize, usize)|
    {
        let size = remaining.min(16384);
        let mut data = Vec::with_capacity(size);
        for i in 0..size {
            let value = bytes.raw_get::<i32>(start + i + 1)?;
            if !(-128..=255).contains(&value) { return Err(super::bad()); }
            data.push(value as u8);
        }
        let (state, used) = animal_catalog.script_animal_prefix(registry, item, &data)
            .ok_or_else(super::bad)?;
        if validate_only {
            if used != remaining { return Err(super::bad()); }
            return Ok((None, used));
        }
        let row = lua.create_table()?;
        state.project_animal(lua, &api, &row)?;
        Ok((Some(row), used))
    })?)?;
    let build = lua.create_function(move |lua, (api, id, handle, age): (Table, u16, i32, f32)| {
        let Some(view) = definitions.script_preview(id, handle, age) else {
            return Ok(None);
        };
        Projection { lua, api: &api }.preview_row(view).map(Some)
    })?;
    let uses = lua.create_function(|_, (max, fraction): (i32, f32)| {
        if !fraction.is_finite() { return Err(super::bad()); }
        Ok((max as f32 * fraction) as i32)
    })?;
    let single = lua.create_function(|_, n: f64| Ok(n as f32))?;
    let previews = lua.load(FACTORY).set_mode(ChunkMode::Text)
        .call::<Table>((api.clone(), build, uses, single.clone(), item_leaf_accessors(lua)?))?;
    lua.load(SCRATCH).set_mode(ChunkMode::Text).call::<()>((api, previews, single))
}

const FACTORY: &str = r#"
local api,build,uses,float,access=...
local previews=setmetatable({},{__mode='k'})
local scripts,items=api.scriptMethods,api.itemMethods
local manager,clock=getScriptManager(),getGameTime()
-- Equip frames reserve -1 for an empty hand. Allocate from -2 down.
local nextHandle=-1
local function allocate()
    assert(nextHandle>-2147483647,'item preview limit')
    nextHandle=nextHandle-1
    return nextHandle
end
local function copy(to,source,stack,depth)
    assert(depth<=32 and not stack[source],'invalid item table')
    stack[source]=true
    for key,value in pairs(source) do
        if type(value)=='table' then to[key]=copy({},value,stack,depth+1)
        else to[key]=value end
    end
    stack[source]=nil
    return to
end
function items:copyModData(source)
    local data=self.modData
    if data then for k in pairs(data) do data[k]=nil end end
    if source then
        local dest=self:getModData()
        if dest then copy(dest,source,{},0) end
    end
end
items.CopyModData=items.copyModData
-- A texture in the server VM is an identifier. Never load a resource
-- or resolve a filename supplied by an inventory table.
local textures,assigned={},setmetatable({},{__mode='k'})
local function texture(name)
    if not textures[name] then textures[name]={getName=function() return name end} end
    if api.bindTextureMetadata then api.bindTextureMetadata(textures[name],name) end
    return textures[name]
end
local function icon(script)
    local key=script and script:getIcon()
    if key and key~='' and key~='None' then return 'Item_'..key end
end
local iconNames
local function shared(name)
    if textures[name] then return textures[name] end
    if not iconNames then
        iconNames={}
        local all=manager:getAllItems()
        for i=0,all:size()-1 do
            local id=icon(all:get(i))
            if id then iconNames[id]=true end
        end
    end
    if iconNames[name] then return texture(name) end
end
api.scriptTexture,api.knownScriptTexture=texture,shared
function scripts:getNormalTexture()
    local name=icon(self)
    if name then return texture(name) end
end
function items:allowRandomTint()
    local asset=self:getClothingItem()
    return asset~=nil and asset.allowRandomTint==true
end
function items:getWorldAlpha() return self.worldAlpha or 1 end
function items:setWorldAlpha(value)
    assert(type(value)=='number' and value==value and math.abs(value)<math.huge,'invalid world item alpha')
    self.worldAlpha=value
end
function items:getWorldTexture()
    if self.worldTexture~=nil then return self.worldTexture or nil end
    local name=icon(self:getScriptItem())
    if name then return name:gsub('Item_','media/inventory/world/WItem_')..'.png' end
end
function items:setWorldTexture(name)
    assert(name==nil or type(name)=='string')
    self.worldTexture=name or false
end
for _,key in ipairs({'TextureBurnt','TextureCooked','Texturerotten'}) do
    local field=key
    items['get'..key]=function(self) return self[field] end
    items['set'..key]=function(self,v)
        assert(v==nil or type(v)=='table' and type(v.getName)=='function')
        self[field]=v
    end
end
local function mask(key,getter)
    local function resolve(name)
        return shared(name) or texture('media/inventory/Question_On.png')
    end
    items['set'..key]=function(self,name) self[key]=resolve(name) end
    items['get'..key]=function(self)
        if self[key] then return self[key] end
        local def=self:getScriptItem()
        local name=def and def[getter](def)
        if name then self[key]=resolve('Item_'..name) end
        return self[key]
    end
end
mask('TextureColorMask','initialIconColorMask')
mask('TextureFluidMask','getIconFluidMask')
function items:getTexture()
    local custom=self.modData and self.modData.customInventoryIcon
    if type(custom)=='string' then
        local value=shared(custom)
        if value then return value end
    end
    if assigned[self]~=nil then return assigned[self] or nil end
    if self.animal and self.animal.getInventoryIconTextureName then
        return texture(self.animal:getInventoryIconTextureName())
    end
    local name=icon(self:getScriptItem())
    if name then return texture(name) end
end
function items:setTexture(value)
    assert(value==nil or type(value)=='table' and type(value.getName)=='function')
    assigned[self]=value or false
end
items.getTex,items.getIcon,items.setIcon=items.getTexture,items.getTexture,items.setTexture
local function selectIcon(item,icons,index)
    if not icons or not index or index<0 or index>=icons:size() then return false end
    local iconName=icons:get(index)
    if type(iconName)~='string' or not iconName:find('%S') then return false end
    item:setTexture(texture('Item_'..iconName))
    return true
end
function items:synchWithVisual()
    local icons=self.getIconsForTexture and self:getIconsForTexture()
    if self.getModelIndex then
        if self:getModelIndex()==-1 then self:setModelIndex(-1) end
        selectIcon(self,icons,self:getModelIndex())
    end
    local visual=self:getVisual()
    if not visual or not (self:IsClothing() or self:IsInventoryContainer()) then return end
    if self:IsClothing() and self.getBloodClothingType and self:getBloodClothingType() then
        BloodClothingType.calcTotalBloodLevel(self)
        BloodClothingType.calcTotalDirtLevel(self)
    end
    local model=self:getClothingItem()
    if not model then return end
    local tint=model.allowRandomTint and not self:isCustomColor() and visual:getTint(model)
    if tint then self:setColor(Color.new(tint.r,tint.g,tint.b))
    else self:setColor(Color.new(self:getColorRed(),self:getColorGreen(),self:getColorBlue())) end
    local choice=visual:getTextureChoice()
    if (model.baseTextures and model.baseTextures:size()>1 or choice and choice>=0)
        and not selectIcon(self,icons,visual:getBaseTexture()) then selectIcon(self,icons,choice) end
end
function items:setLockedBy(value)
    assert(value==nil or type(value)=='string')
    if self.book then self.book.LockedBy=value end
end
local function pick(values)
    local n=values:size()
    if n>0 then return values:get(ZombRand(n)) end
end
local function translated(key,...)
    if type(getText)=='function' then return getText(key,...) end
end
local function title(item,key,label)
    item:getModData().literatureTitle=key
    -- An untranslated VM exposes the actual registry key.
    item:setName(label or key)
end
local function titleWithoutIssue(item,key)
    return translated('IGUI_MagazineNameNoIssue',item:getDisplayName(),translated(key) or key)
end
local resultDate
do
    local dates=setmetatable({},{__mode='k'})
    local methods={}
    local meta={__index=methods,__metatable=false,__newindex=function() error('immutable issue date') end}
    local function int(v)
        assert(type(v)=='number' and v%1==0 and v>=-2147483648 and v<=2147483647,'invalid issue date')
        return math.floor(v)
    end
    function resultDate(year,month)
        local date=setmetatable({},meta)
        dates[date]={year=int(year),month=int(month)}
        return date
    end
    function methods:year() return dates[self].year end
    function methods:month() return dates[self].month end
    function methods:equals(other)
        local a,b=dates[self],dates[other]
        return b~=nil and a.year==b.year and a.month==b.month
    end
    function methods:hashCode()
        return (31*self:year()+self:month()+2147483648)%4294967296-2147483648
    end
    function methods:toString()
        return string.format('DateResult[year=%d, month=%d]',self:year(),self:month())
    end
    meta.__eq,meta.__tostring=methods.equals,methods.toString
    RecipeCodeHelper={DateResult={new=resultDate}}
end
local function date(item,earliest)
    local month=1+ZombRand(7)
    local sandbox=getSandboxOptions()
    local year=sandbox:getFirstYear()+sandbox:getOptionByName('StartYear'):getValue()-1
    if not item:hasTag(ItemTag.NEW) then
        year=earliest+ZombRand(year-earliest)
        if year~=1993 then month=1+ZombRand(12) end
    end
    return resultDate(year,month)
end
local function magazine(item,key,name,issue)
    local month,year=issue:month(),issue:year()
    local label=translated('Sandbox_StartMonth_option'..month)
    local display=label and translated('IGUI_MagazineName',name,label,year)
    title(item,string.format('%s_%d_%d',key,month,year),display)
end
local function comic(item,entry)
    if not entry then return end
    local count,key=entry:getIssues(),entry:getTranslationKey()
    if count==0 then
        title(item,key,titleWithoutIssue(item,key))
    else
        local issue=ZombRand(count)
        local number=string.format('#%0'..#tostring(count)..'d',issue)
        title(item,key..'#'..issue,translated('IGUI_MagazineName',item:getDisplayName(),
            translated(key) or key,number))
    end
end
local function basic(item,registry)
    local entry=pick(registry:values())
    if not entry then return end
    local key=entry:getTranslationKey()
    title(item,item:getType()..'_'..key,titleWithoutIssue(item,key))
end
-- Ordered indices into the paired base registries. Repeated entries
-- and explicit weights in the creation pools are both significant.
local draws={
    STOCK_CERTIFICATE_1={
        32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,
        54,55,56,57,58,59,60,61,62
    },
    STOCK_CERTIFICATE_2={
        0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,
        22,23,24,25,26,27,28,29,30,31
    },
    FOOD_RECIPES={
        'MakeBaguetteDough','MakeBiscuits','MakeBreadDough','MakeCabbageRolls',
        'MakeCakeBatter','MakeChocolateChipCookieDough','MakeChocolateCookieDough','MakeFriedOnionRings',
        'MakeFriedShrimp','MakeGuacamole','MakeJar','MakeMaki',
        'MakeOatmealCookieDough','MakeOnigiri','MakePieDough','MakePizza',
        'MakeShortbreadCookieDough','MakeSugarCookieDough','MakeSushi','PrepareMuffins'
    },
    ARMOR_SCHEMATICS={
        'Assemble_Articulated_Shin_Armor','Assemble_Articulated_Thigh_Armor','Assemble_Forearm_Armor','Assemble_FullMetal_Forearm_Armor','Assemble_Shin_Armor',
        'Assemble_Simple_Shoulder_Armor','Assemble_Thigh_Armor','Forge_Armored_Gloves','Forge_Body_Armor','Forge_CoatOfPlates',
        'Forge_Codpiece','Forge_Gorget','Forge_Metal_Helmet','Forge_Metal_Mask','MakeBodyMagazineArmor',
        'MakeBoneBodyArmor','MakeBoneChoker','MakeBoneForearmArmor','MakeBoneShinArmor','MakeBoneShoulderArmor',
        'MakeBoneThighArmor','MakeCraftedGasMaskFilter','MakeForearmBulletproofVestArmor','MakeForearmMagazineArmor','MakeImprovisedGasMask',
        'MakeLargeBoneBead','MakeScrapMetalBodyArmor','MakeScrapMetalHelmet','MakeScrapMetalShoulderArmor','MakeScrapMetalThighArmor',
        'MakeShinBulletproofVestArmor','MakeThighBulletproofVestArmor','MakeTireBodyArmor','MakeTireForearmArmor','MakeTireShinArmor',
        'MakeTireShoulderArmorLeft','MakeTireShoulderArmorRight','MakeTireThighArmor','MakeWoodBodyArmor','MakeWoodForearmArmor',
        'MakeWoodShinArmor','MakeWoodShoulderArmor','MakeWoodThighArmor','RechargeFilters','SewElbowPads',
        'SewKneePads','SewLeatherCodpiece','SewLeatherGaiter','SewLeatherGorget','SewLeatherPants',
        'SewLeatherVambrace','SpikeArmorWelding','SpikePadding',
    },
    BLACKSMITH_TOOLS_SCHEMATICS={
        'Forge_Ball_Peen_Hammer_Head','Forge_Bucket','Forge_Buckle','Forge_Carpentry_Chisel','Forge_Clawhammer_Head',
        'Forge_Club_Hammer_Head','Forge_Corkscrew','Forge_Crowbar','Forge_Door_Knob','Forge_Draw_Plate',
        'Forge_Drill','Forge_File','Forge_Fine_Scissors','Forge_Fireplace_Poker','Forge_Fishing_Hooks',
        'Forge_Fleshing_Tool','Forge_Forceps','Forge_Garden_Hoe_Head','Forge_Gardening_Trowel','Forge_Hand_Axe_Head',
        'Forge_Hand_Scythe_Head','Forge_Heading_Tool','Forge_Heading_Tool','Forge_Hinge','Forge_JarLid',
        'Forge_Lantern','Forge_Masons_Chisel','Forge_Masons_Trowel','Forge_Metalworking_Chisel','Forge_Metalworking_Pliers',
        'Forge_Metalworking_Punch','Forge_Nails','Forge_Needle','Forge_Old_Axe_Head','Forge_Pick_Axe_Head',
        'Forge_Saw','Forge_Scissors','Forge_Scythe_Head','Forge_Sheep_Shears','Forge_Sledgehammer_Head',
        'Forge_Smithing_Hammer_Head','Forge_Spade_Head','Forge_Straight_Razor','Forge_Tongs','Forge_Tweezers',
        'Forge_Wood_Axe_Head','Forge_Wrench','MakeCrudeWhetstone',
    },
    EXPLOSIVE_SCHEMATICS={
        'AddCraftedTriggerToBomb','AddMotionSensorV1ToBomb','AddMotionSensorV2ToBomb','AddMotionSensorV3ToBomb','AddTimerToBomb',
        'MakeAerosolBomb','MakeFlameBomb','MakeNoiseMaker','MakePipeBomb','MakeRemoteControllerV1',
        'MakeRemoteControllerV2','MakeRemoteControllerV3','MakeRemoteTrigger','MakeSmokeBomb','MakeTimer',
    },
    MELEE_WEAPON_SCHEMATICS={
        'BarbedWireWeapon','BoneSpikeWeapon','CanReinforceWeapon','CarveBat','CarveShortBat',
        'Forge_Crude_Blade','Forge_Crude_Shortsword_Blade','Forge_Crude_Sword_Blade','Forge_Hunting_Knife_Blade','Forge_Large_Knife_Blade',
        'Forge_Long_Crude_Blade','ForgeMaceHead','Forge_Machete_Blade','Forge_Machete_Blade','Forge_Scrap_Shortsword',
        'Forge_ShortSwordBlade','Forge_Small_Knife','Forge_Sword_Blade','MakeBoneClub','MakeBoneHatchetHead',
        'MakeBrakeWeapon','MakeBucketMaul','MakeGardenForkHeadWeapon','MakeGlassShiv','MakeJawboneAxe',
        'MakeJawboneClub','MakeJawboneMorningstar','MakeKettleMaul','MakeLargeStoneAxeHead','MakeRakeHeadWeapon',
        'MakeSawPlank','MakeSawbladeWeapon','MakeShiv','MakeSpadeHeadCudgel','MakeSpikedClub',
        'MakeStoneMaulHead','MakeToothbrushShiv','SheetMetalWeapon',
    },
    SURVIVAL_SCHEMATICS={
        'AssembleAdvancedFramepack','AssembleLargeFramepack','AssembleSmallFramepack','BindSpear','CarveBucket',
        'CarveFleshingTool','CarveKnittingNeedles','CarveWhistle','CarveWoodenSpade','FireHardenSpear',
        'MakeBoneAwl','MakeBoneFishingHook','MakeBoneSewingNeedle','MakeCageTrap','MakeComfreyPoultice',
        'MakeCraftedGasMaskFilter','MakeCrudeWhetstone','MakeFishingRod','MakeImprovisedFlashlight','MakeImprovisedGasMask',
        'MakeImprovisedLantern','MakeImprovisedLighter','MakeLargeStoneAxeHead','MakePlantainPoultice','MakeScrewdriver',
        'MakeSnareTrap','MakeStickTrap','MakeStoneAwl','MakeStoneBlade','MakeStoneBladeSaw',
        'MakeStoneBladeScythe','MakeStoneChisel','MakeStoneDrill','MakeStoneMaulHead','MakeTarpChestRig',
        'MakeTrapBox','MakeWildGarlicPoultice','MakeWoodenBoxTrap','RechargeFilters','SewBandolier',
        'SewBelt','SewCrudeLeatherBackpack','SewFurredHideCoat','SewFurredHideJacket','SewHideBoots',
        'SewHideCoat','SewHideFannyBag','SewHideHoodie','SewHideJacket','SewHidePants',
        'SewHideSleepingBag','SewHolster','SewHolsterDouble','SewLeatherGloves','SewLeatherToolRoll',
        'SewLeatherWaterBag','SewSandals','SewSheepskinPants','SewSheepskinVest','SharpenBone',
    },
    COOKWARE_SCHEMATIC={
        'Forge_Baking_Pan','Forge_Baking_Tray','Forge_Cooking_Pot','Forge_Frying_Pan',
        'Forge_Roasting_Pan'
    },
    SEWING_PATTERNS={
        'KnitBalaclavaFace','KnitBalaclavaFull','KnitBeany','KnitLegwarmers',
        'KnitScarf','KnitSocks','KnitSweaterVest','KnitWoolyHat',
        'SewDressKnees','SewDressLong','SewLongjohns','SewLongjohnsBottom',
        'SewShirt','SewShirtSleeveless','SewSkirtKnees','SewSkirtLong',
        'SewTrousers'
    },
    PHOTOS={
        0,185,186,187,188,189,190,191,192,193,194,195,196,3,197,198,199,200,201,6,202,203,
        204,10,205,206,207,208,209,210,16,211,212,213,214,215,216,217,218,219,220,221,222,223,
        224,225,226,227,21,228,22,229,230,231,23,232,233,234,235,236,237,238,239,240,241,242,
        243,27,244,245,246,247,248,249,250,251,252,253,254,255,256,257,258,259,260,261,262,39,
        263,264,265,49,266,267,64,268,65,269,69,70,270,271,272,273,76,274,275,78,276,277,
        81,278,279,280,281,282,283,284,285,286,287,288,94,95,289,101,290,291,292,104,293,105,
        294,295,296,297,298,299,107,108,300,301,302,303,304,305,306,307,308,309,310,311,312,313,
        314,315,316,317,318,319,320,321,322,323,324,325,326,327,328,329,330,331,332,129,333,334,
        335,336,337,338,339,340,341,342,343,344,345,346,132,347,348,349,350,351,352,353,135,354,
        355,137,356,357,358,359,360,361,362,363,364,365,366,367,368,369,370,371,372,373,374,375,
        376,377,378,379,380,381,382,383,384,385,386,387,388,389,390,391,392,393,394,395,396,397,
        398,399,400,401,402,403,404,405,406,407,408,409,410,411,412,413,150,414,415,416,417,418,
        419,420,421,422,423,424,425,426,427,428,429,430,431,432,433,434,435,436,437,438,439,440,
        441,442,443,444,445,446,447,448,449,450,451,452,453,454,455,456,457,458,459,460,461,462,
        463,464,465,466,467,468,469,470,471,472,473,474,475,476,477,478,479,480,177,178,481,482,
        483,484,485,486,487,488,489,182,490,491,492,493,494,495
    },
    SECRET_PHOTOS={
        176,97,171,166,181,179,169,165,174,143,59,79,163,141,124,90,173,131,96,109,164,88,
        87,144,102,140,50,162,172,60,183,122,99,25,13,167,5,26,84,8,98,64,123,121,
        182,100,180,184
    },
    RACY_PHOTOS={
        176,97,181,174,143,59,109,50,98,182,180,184
    },
    VERY_OLD_PHOTOS={
        120,153,67,91,0,23,80,134,16,27,101,148,126,18,93,156,157,152,24,89,43,47,
        118,127,36,35,20,42,111,119,66,72,46,61,49,132,150,158,19,34,85,52,58,40,
        51,57,48,32,114,73,44,56,45,2,1,104,4,116,108,129,70,11,133,110,37,74,
        76,160,149,159,103,177,178,128,17,14,92,30,112,175,130,63,15,115,9,71,7,75,
        68,77,33,117,146,12,54,145,41,10,161,31,168,147,107,106,105,142,151,78,94,21,
        184,180,22,69,6,39,113,38,154,155,125,138,139,137,62,3,65,86,170,81,135,82,
        83,136,53,55,29,28
    },
    PET_NAMES={
        0,1,2,3,4,5,5,6,7,8,9,9,10,10,10,11,12,13,14,15,16,17,
        18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,32,32,32,33,34,35,36,
        37,37,37,37,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,53,
        54,55,56,57,57,58,59,60,61,62,63,64,65,66,67,68,69,70,71,72,73,74,
        75,76,77,78,79,80,81,82,83,84,84,84,85,86,87,88,89,90,91,92,93,94,
        95,96,97,98,99,100,100,100,101,102,103,104,105,106,107,108,109,110,111,113,114,115,
        116,117,118,118,119,120,121,122,123,124,125,125,125,126,127,128,128,128,129,130,130,131,
        132,133,134,135,136,137,138,139,140,141,142,143,144,145,146,147,148,149,150,151,152,153,
        154,155,156,157,157,158,158,159,160,161,162,163,164,165,166,167,167,167,167,168,169,170,
        171,172,173,174,175,175,176,176,176,176,177,178,179,180,181,182,183,184,185,186,187,188,
        189,190,190,191,192,193,194,195,196,197,198,199,200,200,200,201,202,203,204,204,205,206,
        207,208,209,210,211,212,213,214,215,216,217,218,219,220,221,222,223,224,225,226,227,228
    },
    OLD_NEWSPAPER={
        2,2,7,7,7,4,4,4,12,12,12,11,11,10,10,10,8,6,6,1,9,16,
        0,14,18,15,5,13,21,20,19,17,3
    },
    GENERIC_MAIL={
        0,1,2,3,4,5,7,8,9,10,11,12,14,15,16,17,19,20,21,22,23,13
    },
    GENERIC_MAIL_WEIGHTS={
        10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,10,80
    },
    LETTER_HANDWRITTEN={
        6,7,9,11,17,18,19,20,21,22,23,13
    },
    LETTER_HANDWRITTEN_WEIGHTS={
        10,10,10,10,10,10,10,10,10,10,10,100
    },
    POSTCARD={
        0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,
        22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,
        44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,
        66,67,68,69,70,71,72,73,74,75,76,77,78,79,80,81,82,83,84,85,86,87,
        88,89,90,91,92,93,94,95,96,97,98,99,100,101,102,103,104,105,106,107,108,109,
        110,111,112,113,114,115,116,117,118,119,120,121,122,123,124,125,126,127,128,129,130,131,
        132,133,134,135,136,137,138,139,140,141,142,143,144,145,146,147,148,149,150,151,152,153,
        154,155,156,157,158,159,160,161,162,163,164,165,166,167,168,169,170,171,172,173,174,175,
        176,177,178,179,180,181,182,183,184,185,186,187,188,189,190,191,192,193,194,195,196,197,
        198,199,200,201,202,203,204,205,206,207,208,209,210,211,212,213,214,215,216,217,218,219,
        220,221,222,223,224,225,226,227,228,229,230,231,232,233,234,235,236,237,238,239,240,241,
        242,243,244,245,246,247,248,249,250,251,252,253,254,255,256,257,258,259,260,261,262,263,
        264,265,266,267,268,269,270,271,272,273,274,275,276,277,278,279,280,281,282,283,284,285,
        286,287,288,289,290,291,292,293,294,295,296,297,298,299
    },
    POSTCARD_WEIGHTS={
        10,10,10,30,10,10,10,10,10,10,20,10,10,10,10,10,10,10,10,10,10,10,
        10,10,10,10,10,10,10,10,20,10,10,20,20,10,10,10,10,10,10,10,20,10,
        10,10,10,10,10,10,10,10,10,10,20,10,10,10,10,20,10,10,10,10,10,10,
        10,10,10,10,10,10,10,10,10,30,10,30,10,10,10,20,10,20,10,20,10,30,
        10,10,10,10,10,10,10,10,30,10,10,10,10,10,10,10,10,10,30,10,50,10,
        10,20,20,10,10,10,10,10,10,10,10,10,10,10,10,20,10,30,20,20,10,10,
        20,10,10,10,10,10,10,10,10,10,10,20,10,10,10,10,10,10,10,10,10,10,
        10,20,20,20,10,20,30,10,20,10,10,10,20,10,20,10,10,10,10,10,10,10,
        10,10,10,10,20,10,10,10,30,10,10,10,10,20,10,10,10,10,10,10,10,20,
        10,10,10,10,20,20,10,10,10,10,10,10,20,20,10,20,20,10,30,20,10,30,
        10,10,30,30,30,10,20,10,10,10,10,20,10,10,10,10,10,10,10,10,20,20,
        10,10,10,10,10,10,10,10,10,30,10,20,30,30,30,20,30,20,10,30,10,10,
        10,10,10,30,10,10,10,10,10,10,10,20,10,10,20,10,10,10,10,10,10,10,
        10,10,10,10,10,10,20,30,10,10,10,10,10,10
    },
}
local function draw(registry,pool)
    local values=registry:values()
    if not pool then return pick(values) end
    local slots,weights=draws[pool],draws[pool..'_WEIGHTS']
    if not weights then return values:get(slots[1+ZombRand(#slots)]) end
    local total=0
    for i=1,#weights do total=total+weights[i] end
    local roll=ZombRand(total)
    for i=1,#weights do
        roll=roll-weights[i]
        if roll<0 then return values:get(slots[i]) end
    end
end
local function named(item,label,field,value)
    item:setName(label)
    item:getModData()[field]=value
end
local function display(item,pattern,key)
    local subject=translated(key) or key
    return translated(pattern,item:getDisplayName(),subject) or key
end
local function photo(item,kind,key)
    local unique=string.format('%s_%s_%d',kind,key,ZombRand(1000000))
    named(item,display(item,'IGUI_PhotoOf',key),'literatureTitle',unique)
    item:getModData().collectibleKey=key
end
local callbacks={}
local function picture(suffix,kind,registry,pool)
    callbacks['onCreate'..suffix]=function(item)
        local entry=draw(Registries[registry],pool)
        if entry then photo(item,kind,entry:getTranslationKey()) end
    end
end
picture('Photo','OldPhoto','PHOTO','PHOTOS')
picture('SecretPhoto','SecretPhoto','PHOTO','SECRET_PHOTOS')
picture('RacyPhoto','RacyPhoto','PHOTO','RACY_PHOTOS')
picture('VeryOldPhoto','VeryOldPhoto','PHOTO','VERY_OLD_PHOTOS')
picture('Doodle','Doodle','DOODLE')
picture('DoodleKids','Doodle','DOODLE_KIDS')
picture('Postcard','Postcard','POSTCARD')
local function collectible(suffix,template,registry,pool)
    callbacks['onCreate'..suffix]=function(item)
        local entry=draw(Registries[registry],pool)
        if not entry then return end
        local text=display(item,template,entry:getTranslationKey())
        named(item,text,'collectibleKey',text)
    end
end
collectible('OldNewspaper','IGUI_Newspaper_Name','OLD_NEWSPAPER','OLD_NEWSPAPER')
collectible('DogTagPet','IGUI_ItemWithDisplayName','PET_NAME','PET_NAMES')
collectible('SnowGlobe','IGUI_SnowGlobeOf','POSTCARD','POSTCARD')
function callbacks.onCreateLocket(item)
    local entry=pick(Registries.LOCKET:values())
    if not entry then return end
    local key=entry:getTranslationKey()
    named(item,display(item,'IGUI_LocketText',key),'collectibleKey',item:getType()..'_'..key)
end
local function mail(item,pool)
    local entry=draw(Registries.LETTER,pool)
    if not entry then return end
    local key=entry:getTranslationKey()
    item:setName(translated(key) or key)
end
function callbacks.onCreateGenericMail(item) mail(item,'GENERIC_MAIL') end
function callbacks.onCreateLetterHandwritten(item) mail(item,'LETTER_HANDWRITTEN') end
function callbacks.onCreateRecipeMagazine(item)
    item:getModData().literatureTitle=item:getFullType()
end
local function beverageColor(item,color)
    item:setColor(color)
    item:setColorRed(color.r)
    item:setColorGreen(color.g)
    item:setColorBlue(color.b)
    item:setCustomColor(true)
end
local function bottleColor(name,fallback)
    if name=='Cola' then return Color.new(1,0,0) end
    if name=='GingerAle' then return Color.new(0,0,1) end
    if name=='SodaLime' then return Color.new(0,1,0) end
    if name=='SodaPop' then return Color.new(1,0.8,0) end
    return fallback
end
function callbacks.onCreatePopBottle(item)
    if not api.editablePreview(item) then return end
    local vessel=item:getFluidContainer()
    local fluid=vessel and vessel:getPrimaryFluid()
    if not fluid then return end
    local name=fluid:getFluidTypeString()
    item:setModelIndex(name=='SodaPop' and 1 or 0)
    beverageColor(item,bottleColor(name,vessel:getColor()))
end
function callbacks.onCreateSodaCan(item)
    if not api.editablePreview(item) then return end
    local vessel=item:getFluidContainer()
    local fluid=vessel and vessel:getPrimaryFluid()
    if fluid then beverageColor(item,fluid:getColor()) end
end
function callbacks.setPrintMediaInfo(item,key,info,text,id)
    local data=item:getModData()
    data.printMedia={title=key,info=info,text=text,id=id}
    data.literatureTitle=key
end
function callbacks.nameNewspaper(item,entry)
    if not entry then return end
    local issues=entry:getIssues()
    local issue=pick(issues)
    if not issue then return end
    if item:hasTag(ItemTag.NEWSPAPER_NEW) then issue=issues:get(issues:size()-1) end
    local key=entry:getTitle(issue)
    item:setName(translated(key) or key)
    callbacks.setPrintMediaInfo(item,key,entry:getTranslationInfoKey(issue),
        entry:getTranslationTextKey(issue),entry:toString())
end
local function newspaper(suffix,id)
    callbacks['onCreate'..suffix..'Newspaper']=function(item)
        local publications=Registries.NEWSPAPER
        local entry
        if id then entry=publications:get(ResourceLocation.of(id))
        else entry=pick(publications:values()) end
        callbacks.nameNewspaper(item,entry)
    end
end
newspaper('Recent')
newspaper('DispatchNew','NationalDispatch')
newspaper('HeraldNew','KentuckyHerald')
newspaper('KnewsNew','KnoxKnews')
newspaper('TimesNew','LouisvilleSunTimes')
local function flier(item,entry)
    if not entry then return end
    local key=entry:getTranslationKey()
    callbacks.setPrintMediaInfo(item,key,entry:getTranslationInfoKey(),
        entry:getTranslationTextKey(),entry:toString())
    item:setName(display(item,'IGUI_Newspaper_Name',key))
end
function callbacks.onCreateFlier(item) flier(item,pick(Registries.FLIER:values())) end
function callbacks.onCreateFlierNolan(item)
    flier(item,Registries.FLIER:get(ResourceLocation.of('NolansUsedCars')))
end
function callbacks.onCreateBrochure(item) flier(item,pick(Registries.BROCHURE:values())) end
function callbacks.onCreatePaperwork(item)
    local index=1+ZombRand(6)
    item:setTexture(texture('Item_Paperwork'..index))
    item:setWorldStaticModel('Paperwork'..index)
end
function callbacks.onCreateStockCertificate(item)
    local second=ZombRand(2)==0
    local pool=second and 'STOCK_CERTIFICATE_2' or 'STOCK_CERTIFICATE_1'
    local company=draw(Registries.BUSINESS,pool)
    if not company then return false end
    item:getModData().collectibleKey=item:getDisplayName()
    if second then
        item:setTexture(texture('Item_StockCertificate2'))
        item:setWorldStaticModel('StockCertificate2')
    end
    item:setName(display(item,'IGUI_ItemWithDisplayNameNoQuote',company:getTranslation()))
    item:setCustomName(true)
end
function callbacks.onCreateHottieZ(item)
    local alternate=ZombRand(20)==0
    local issue=date(item,alternate and 1973 or 1953)
    local name=item:getDisplayName()
    if alternate then
        item:setTexture(texture('Item_MagazineNudie2'))
        item:setWorldStaticModel('HottieZGround2')
        item:setStaticModel('HottieZ2')
        name=translated('IGUI_MagazineTitle_HunkZ') or 'IGUI_MagazineTitle_HunkZ'
    end
    magazine(item,alternate and 'HunkZ' or 'HottieZ',name,issue)
end
local prizes={1,2,5,10,20,50,100,500,1000,5000,10000}
local prizeWeights={500,300,200,100,50,25,10,5,2,1,1}
function callbacks.scratchTicketWinner(item)
    local total=0
    for _,w in ipairs(prizeWeights) do total=total+w end
    local roll=ZombRand(total)
    for i,w in ipairs(prizeWeights) do
        roll=roll-w
        if roll<0 then
            local prize='$'..prizes[i]
            item:setName(translated('IGUI_ScratchingTicketNameWinner',item:getDisplayName(),prize) or prize)
            item:setTexture(texture('Item_ScratchTicket_Winner'))
            item:setWorldStaticModel('ScratchTicket_Winner')
            return
        end
    end
end
local function fullName(female)
    local factory=SurvivorFactory
    if not factory or factory.Surnames:isEmpty() then return end
    if female==nil then female=ZombRand(2)==0 end
    local first=female and factory.FemaleForenames or factory.MaleForenames
    if first:isEmpty() then return end
    return factory.getRandomForename(female)..' '..factory.getRandomSurname()
end
local function idCard(item,female,lock)
    local name=fullName(female)
    if not name then return false end
    item:setName(translated('IGUI_ItemWithDisplayName',item:getDisplayName(),name) or name)
    if lock and item.book then item:setLockedBy(tostring(ZombRand(1000000))) end
end
local function createFilterForMask(item,key,field)
    if not key then return end
    rawset(item:getModData(),field,key:id())
    item:setUsedDelta(float(ZombRand(1000)/1000))
end
function callbacks.onCreateGasMask(item)
    if not api.editablePreview(item) or not item:IsClothing() or not item.setUsedDelta then return end
    local keys=ItemKey.Drainable
    if item:hasTag(ItemTag.GAS_MASK) then createFilterForMask(item,keys.GASMASK_FILTER,'filterType')
    elseif item:hasTag(ItemTag.RESPIRATOR) then createFilterForMask(item,keys.RESPIRATOR_FILTERS,'filterType')
    elseif item:hasTag(ItemTag.IMPROVISED_GAS_MASK) then createFilterForMask(item,keys.RAG_FILTER,'filterType')
    elseif item:hasTag(ItemTag.SCBA) then createFilterForMask(item,keys.OXYGEN_TANK,'tankType') end
end
function callbacks.onCreateMonogram(item) return idCard(item,nil,false) end
function callbacks.onCreateIDCard(item) return idCard(item,nil,true) end
function callbacks.onCreateIDCardFemale(item) return idCard(item,true,true) end
function callbacks.onCreateIDCardMale(item) return idCard(item,false,true) end
local function card(item,key)
    local name=fullName()
    if not name then return false end
    local job=translated(key) or key
    item:setName(translated('IGUI_ItemWithDisplayNameAndJob',item:getDisplayName(),name,job) or name)
end
function callbacks.onCreateBusinessCard(item)
    local job=pick(Registries.JOB:values())
    if not job then return false end
    return card(item,job:translationKey())
end
function callbacks.onCreateBusinessCardNolan(item)
    local job=Registries.FLIER:get(ResourceLocation.of('NolansUsedCars'))
    if not job then return false end
    return card(item,job:getTranslationKey())
end
local function recipeName(key)
    if type(getRecipeName)=='function' then return getRecipeName(key) or key end
    return key
end
local function schematic(item,pool,chance)
    local count=1
    if chance and ZombRand(100)<chance then count=math.min(5,2+ZombRand(#pool-1)) end
    local selected=ArrayList.new()
    for i=1,count do
        local key=pool[1+ZombRand(#pool)]
        selected:add(chance and key or recipeName(key))
    end
    item:setLearnedRecipes(selected)
    if count==1 then
        local recipe=selected:get(0)
        if chance then recipe=recipeName(recipe) end
        local text=translated('IGUI_MagazineNameNoIssue',item:getDisplayName(),recipe) or recipe
        named(item,text,'collectibleKey',text)
    end
end
function callbacks.onCreateRecipeClipping(item) schematic(item,draws.FOOD_RECIPES) end
function callbacks.onCreateArmorSchematic(item)
    if not item or not item.book or not api.editablePreview(item)
        or api.inResource and api.inResource(item)
        or api.hasCraftReservations and api.hasCraftReservations(item) then return false end
    access.onCreateArmorSchematic(item,draws.ARMOR_SCHEMATICS,schematic)
end
function callbacks.onCreateBlacksmithToolsSchematic(item)
    if not item or not item.book or not api.editablePreview(item)
        or api.inResource and api.inResource(item)
        or api.hasCraftReservations and api.hasCraftReservations(item) then return false end
    access.onCreateBlacksmithToolsSchematic(item,draws.BLACKSMITH_TOOLS_SCHEMATICS,schematic)
end
function callbacks.onCreateExplosivesSchematic(item)
    if not item or not item.book or not api.editablePreview(item)
        or api.inResource and api.inResource(item)
        or api.hasCraftReservations and api.hasCraftReservations(item) then return false end
    access.onCreateExplosivesSchematic(item,draws.EXPLOSIVE_SCHEMATICS,schematic)
end
function callbacks.onCreateMeleeWeaponSchematic(item)
    if not item or not item.book or not api.editablePreview(item)
        or api.inResource and api.inResource(item)
        or api.hasCraftReservations and api.hasCraftReservations(item) then return false end
    access.onCreateMeleeWeaponSchematic(item,draws.MELEE_WEAPON_SCHEMATICS,schematic)
end
function callbacks.onCreateSurvivalSchematic(item)
    if not item or not item.book or not api.editablePreview(item)
        or api.inResource and api.inResource(item)
        or api.hasCraftReservations and api.hasCraftReservations(item) then return false end
    access.onCreateSurvivalSchematic(item,draws.SURVIVAL_SCHEMATICS,schematic)
end
function callbacks.onCreateCookwareSchematic(item) schematic(item,draws.COOKWARE_SCHEMATIC,40) end
function callbacks.onCreateSewingPattern(item) schematic(item,draws.SEWING_PATTERNS,0) end
local function displaySettings(item,script)
    if not api.editablePreview(item) or item.family~='moveable' then return false end
    local key='location_shop_mall_01_68'
    local sprite=IsoSpriteManager.instance:getSprite(key)
    if not sprite:getName() and sprite.textureName==key then sprite:setName(key) end
    local object=IsoMannequin.new(IsoCell.getInstance(),nil,sprite)
    object:setMannequinScriptName(script)
    local ok,result=api.protectedCall(object.setCustomSettingsToItem,object,item)
    return ok and result~=false
end
function callbacks.onCreateScarecrow(item)
    return displaySettings(item,'MannequinScarecrow02')
end
function callbacks.onCreateSkeletonDisplay(item)
    return displaySettings(item,'MannequinSkeleton01')
end
function callbacks.onCreateSubjectBook(item)
    local book=pick(api.bookMatches(item))
    if not book then return end
    local key=book:translationKey()
    title(item,key,titleWithoutIssue(item,key))
end
function callbacks.onCreateSubjectMagazine(item)
    local entry
    if item:getMagazineSubjects():isEmpty() then entry=pick(Registries.MAGAZINE:values())
    else entry=pick(api.magazineMatches(item)) end
    if not entry then return end
    local key=entry:translationKey()
    magazine(item,key,translated(key) or key,date(item,1970))
end
function callbacks.onCreateTVMagazine(item)
    magazine(item,'TVMagazine',item:getDisplayName(),date(item,1953))
end
function callbacks.onCreateComicBook(item)
    comic(item,pick(Registries.COMIC_BOOK:values()))
end
function callbacks.onCreateComicBookRetail(item)
    local candidates=ArrayList.new()
    local comics=Registries.COMIC_BOOK:values()
    for i=0,comics:size()-1 do
        local entry=comics:get(i)
        if entry:isInPrint() then candidates:add(entry) end
    end
    comic(item,pick(candidates))
end
function callbacks.onCreateCatalogue(item) basic(item,Registries.CATALOGUE) end
function callbacks.onCreateRpgManual(item) basic(item,Registries.RPG_MANUAL) end
ItemCodeOnCreate=ItemCodeOnCreate or {}
for name,callback in pairs(callbacks) do ItemCodeOnCreate[name]=callback end
local fishing=Fishing or {}
local recipeTests=RecipeCodeOnTest or {}
Fishing,RecipeCodeOnTest=fishing,recipeTests
function recipeTests.cutFish(item,actor)
    return not item or not item:IsFood() or item:getActualWeight()>float(0.6)
end
function recipeTests.cutFillet(item,actor)
    return not item or not item:IsFood() or item:getActualWeight()>1
end
function recipeTests.breakGlass(item,actor)
    local fluid=item:getFluidContainer()
    return not fluid or fluid:isEmpty()
end
function recipeTests.hotFluidContainer(item,actor)
    return not item:getFluidContainer() or item:getItemHeat()>float(1.6)
end
function recipeTests.purifyWater(item,actor)
    local fluid=item:getFluidContainer()
    return not fluid or fluid:contains(Fluid.TaintedWater)
end
function recipeTests.canAddToPack(item,actor)
    return not item or not item:IsDrainable() or not item:hasTag(ItemTag.PACKED) or item:getCurrentUsesFloat()<1
end
function recipeTests.genericPacking(item,actor)
    if item:IsFood() and not item:isNormalAndFullFood() then return false end
    if item.getBloodLevel and item:getBloodLevel()>0 then return false end
    if item:IsClothing() and item.getDirtiness and item:getDirtiness()>0 then return false end
    if item:IsInventoryContainer() and not item:isEmpty() then return false end
    if item:getCondition()~=item:getConditionMax() then return false end
    local script=item:getScriptItem()
    return script~=nil and item:getColorRed()==script:getColorRed()
        and item:getColorGreen()==script:getColorGreen() and item:getColorBlue()==script:getColorBlue()
end
function recipeTests.scratchTicket(item,actor)
    return rawget(item:getModData(),'scratched')~=true
end
local function hasPart(item,key)
    local value=rawget(item:getModData(),key)
    return type(value)=='string' and value~='none'
end
function recipeTests.haveFilter(item,actor)
    if not item or not item:IsClothing() then return false end
    if item.hasFilter then return item:hasFilter() end
    return item:hasTag(ItemTag.GAS_MASK,ItemTag.RESPIRATOR,ItemTag.IMPROVISED_GAS_MASK)
        and hasPart(item,'filterType')
end
function recipeTests.noFilter(item,actor) return not recipeTests.haveFilter(item,actor) end
function recipeTests.haveOxygenTank(item,actor)
    if not item or not item:IsClothing() then return false end
    if item.hasTank then return item:hasTank() end
    return item:hasTag(ItemTag.SCBA) and hasPart(item,'tankType')
end
function recipeTests.noOxygenTank(item,actor) return not recipeTests.haveOxygenTank(item,actor) end
function recipeTests.copyKey(item,actor)
    return not item:hasTag(ItemTag.BUILDING_KEY) or item:getKeyId()~=-1
end
local function hasLitSource(square)
    if not square or not square.getObjects then return false end
    local objects=square:getObjects()
    for index=0,objects:size()-1 do
        local obj=objects:get(index)
        local kind=obj.getObjectName and obj:getObjectName()
        if kind=='Fireplace' or kind=='Barbecue' then
            if obj.isLit and obj:isLit() then return true end
        elseif (kind=='Thumpable' or kind=='IsoThumpable' or obj.isThumpable and obj:isThumpable())
            and obj.getModData and rawget(obj:getModData(),'isLit')==true then return true end
    end
    return false
end
function recipeTests.openFire(item,actor)
    local current=actor and actor:getCurrentSquare()
    if not current then return false end
    if current.getRadius then
        local near=current:getRadius(2)
        for i=0,near:size()-1 do if hasLitSource(near:get(i)) then return true end end
    else
        local x,y,z=current:getX(),current:getY(),current:getZ()
        for dx=-1,1 do
            for dy=-1,1 do
                local sq=dx==0 and dy==0 and current or api.retainedSquare(x+dx,y+dy,z)
                if hasLitSource(sq) then return true end
            end
        end
    end
    local square=actor:getSquare()
    return square~=nil and square.hasAdjacentFireObject~=nil and square:hasAdjacentFireObject()
end
local function drawFish(profile)
    local maximum,kg=profile[1],profile[2]
    assert(type(maximum)=='number' and maximum%1==0 and maximum>=20 and maximum<=180)
    assert(type(kg)=='number' and kg>0 and kg<=45)
    local short=math.floor(10+(maximum-10)*0.3333)
    local middle=math.floor(10+(maximum-10)*0.6666)
    -- Chances weight each individual length, not the three bins.
    local sample=ZombRandFloat(0,(short-9)*60+(middle-short)*30+(maximum-middle)*10)
    local function size(label,low,high,start,span,rate)
        local length=low+math.max(0,math.ceil(sample/rate)-1)
        local weight=math.min(45/2.2,start+(length-low)/(high-low)*span)
        return label,length,weight
    end
    if sample<=(short-9)*60 then return size('Small',10,short,0.1,kg*0.2-0.1,60) end
    sample=sample-(short-9)*60
    if sample<=(middle-short)*30 then return size('Medium',short+1,middle,kg*0.2,kg*0.4,30) end
    sample=sample-(middle-short)*30
    return size('Big',middle+1,maximum,kg*0.6,kg*0.4,10)
end
function fishing.onCreateFish(item)
    if not item or not api.editablePreview(item) or not item.food then return end
    local script=item:getScriptItem()
    local profile=script and script[16] and script[16].fishProfile
    if not profile or item:getLuaCreate()~='Fishing.onCreateFish' then return end
    local unit=item:getActualWeight()
    if not unit or unit<=0 then return end
    local size,length,kg=drawFish(profile)
    local scale=2.2*kg/unit
    item:setCalories(item:getCalories()*scale)
    item:setLipids(item:getLipids()*scale)
    item:setCarbohydrates(item:getCarbohydrates()*scale)
    item:setProteins(item:getProteins()*scale)
    item:setWorldScale(length/100)
    item:setBaseHunger(-math.max(kg/profile[3],0.05))
    item:setHungChange(item:getBaseHunger())
    item:setActualWeight(kg*2.2)
    item:setCustomWeight(true)
    if item:getActualWeight()>=45 then size='Big' end
    local key='IGUI_Fish_'..size
    item:setName((getText and getText(key) or key)..' '..script:getDisplayName()..' ')
    if not recipeTests.cutFish(item,nil) then item:setTooltip('Tooltip_Fishing_TooSmallForSlicing') end
end
function fishing.onCreateChum(item)
    if item and api.editablePreview(item) and item:getLuaCreate()=='Fishing.onCreateChum' then
        item:setName(getText and getText('UI_Chum_Blank') or 'UI_Chum_Blank')
    end
end
-- Garment attachment state belongs to the detached item. It
-- round-trips through ordinary modData and never writes C records.
local function equippedPart(v,key)
    local value=rawget(v:getModData(),key)
    if type(value)=='string' and value~='none' then return value end
end
local function hasMaskTag(v)
    return v:hasTag(ItemTag.GAS_MASK,ItemTag.RESPIRATOR,ItemTag.IMPROVISED_GAS_MASK)
end
local function assignPart(v,key,value)
    if not api.editablePreview(v) then return end
    assert(value==nil or type(value)=='string' and #value<=256,'invalid garment attachment')
    local data=v:getModData()
    rawset(data,key,value)
    if key=='tankType' and ItemKey.Clothing.SCBA and v:is(ItemKey.Clothing.SCBA) then
        data.customInventoryIcon=value and 'Item_SCBA_Tank' or 'Item_SCBA'
        v:syncItemFields()
    elseif key=='filterType' and ItemKey.Clothing.HAT_IMPROVISED_GAS_MASK
        and v:is(ItemKey.Clothing.HAT_IMPROVISED_GAS_MASK) then
        data.customInventoryIcon=value and 'Item_GasMask_Crafted_Filtre' or 'Item_GasMask_Crafted'
        v:syncItemFields()
    end
end
local function drainPart(v,key,rate)
    if not api.editablePreview(v) or v:getUsedDelta()<=0 then return end
    local name=equippedPart(v,key)
    local part=name and manager:getItem(name)
    if not part then return end
    local used=float(float(float(rate)*part:getUseDelta())*getGameTime():getMultiplier())
    v:setUsedDelta(float(v:getUsedDelta()-used))
end
local garmentParts={}
function garmentParts:getFilterType() return equippedPart(self,'filterType') end
function garmentParts:hasFilter() return hasMaskTag(self) and self:getFilterType()~=nil end
function garmentParts:setFilterType(value) assignPart(self,'filterType',value) end
function garmentParts:setNoFilter() if hasMaskTag(self) then self:setFilterType(nil) end end
function garmentParts:getTankType() return equippedPart(self,'tankType') end
function garmentParts:hasTank() return self:hasTag(ItemTag.SCBA) and self:getTankType()~=nil end
function garmentParts:setTankType(value) assignPart(self,'tankType',value) end
function garmentParts:setNoTank() if self:hasTag(ItemTag.SCBA) then self:setTankType(nil) end end
function garmentParts:getUsedDelta()
    local data=self:getModData()
    if rawget(data,'usedDelta')==nil then self:setUsedDelta(0) end
    return float(rawget(data,'usedDelta') or 0)
end
function garmentParts:setUsedDelta(value)
    if api.editablePreview(self) then rawset(self:getModData(),'usedDelta',math.max(0,float(value))) end
end
function garmentParts:getUseDelta()
    local script=self:getScriptItem()
    return script and script:getUseDelta() or 0.03125
end
function garmentParts:drainGasMask(rate)
    if self:hasFilter() then drainPart(self,'filterType',rate or 1) end
end
function garmentParts:drainSCBA()
    if not api.editablePreview(self) then return end
    if self:isActivated() and self:hasTank() then drainPart(self,'tankType',0.001) end
    if self:getUsedDelta()<=0 then self:setActivated(false) end
end
local function wearActions(item)
    if not api.editablePreview(item) or not item.IsClothing or not item:IsClothing() then return end
    local script=item:getScriptItem()
    for key,fn in pairs(garmentParts) do item[key]=fn end
    if script and script:initialActivatedItem() then item:setCanBeActivated(true) end
    local alternate=item.getAlternateModelName
    function item:getAlternateModelName()
        if hasMaskTag(self) and not self:hasFilter() or self:hasTag(ItemTag.SCBA) and not self:hasTank() then
            local name=self:getWithoutDrainable()
            local other=name and name:find('%S') and manager:getItem(name)
            if other and other:getClothingItemAsset() then return 'WithoutDrainable' end
        end
        if alternate then return alternate(self) end
    end
    local removeWhenBroken=script and script:initialRemoveOnBroken() or false
    local condition,use,name=item.setCondition,item.Use,item.getName
    function item:isRemoveOnBroken() return removeWhenBroken end
    function item:setRemoveOnBroken(enabled)
        if api.editablePreview(self) then removeWhenBroken=enabled==true end
    end
    function item:getClothingDirtynessIncreaseLevel()
        local option=getSandboxOptions():getOptionByName('ClothingDegradation')
        local setting=option and option:getValue()
        return float(setting==2 and 0.00025 or setting==4 and 0.025 or 0.0025)
    end
    function item:getCorpseSicknessDefense()
        if self:getCondition()<=0 then return 0 end
        local def=self:getScriptItem()
        local defense=def and def:getCorpseSicknessDefense() or 0
        if self:hasFilter() then
            local value=self:getUsedDelta()>0 and (self:hasTag(ItemTag.IMPROVISED_GAS_MASK) and 85 or 100) or 25
            defense=math.max(defense,value)
        end
        return defense
    end
    function item:toString()
        local class=self.family=='alarmclockclothing' and 'AlarmClockClothing' or 'Clothing'
        return class..'{ clothingItemName="'..(self:getClothingItemName() or 'null')..'" }'
    end
    function item:getName(player)
        local fluid=self:getFluidContainer()
        if fluid and fluid.getUiName then return fluid:getUiName() end
        local title=name(self,player)
        if not getText then return title end
        local parts={}
        local function prefix(key) parts[#parts+1]=getText(key) end
        if self:isDirty() then prefix('IGUI_ClothingName_Dirty') end
        if self:isBloody() then prefix('IGUI_ClothingName_Bloody') end
        if self:getWetness()>=100 then prefix('IGUI_ClothingName_Soaked')
        elseif self:getWetness()>25 then prefix('IGUI_ClothingName_Wet') end
        if self:isBroken() then prefix('Tooltip_Clothing_broken')
        elseif self:getCondition()<self:getConditionMax()/3 then prefix('IGUI_ClothingName_Worn') end
        if #parts==0 then return title end
        return getText('IGUI_ClothingNaming',table.concat(parts,', '),title)
    end
    function item:Unwear(drop)
        if not api.editablePreview(self) then return end
        local inv=self:getContainer()
        if not api.isScratchContainer(inv) or inv:getItemById(self:getID())~=self then return end
        local owner=inv:getParent()
        if not api.isPreviewActor(owner) or owner:getInventory()~=inv or not self:isWorn() then return end
        owner:removeWornItem(self)
        -- A clothing event can move, consume or re-equip the item. Dropping
        -- uses the same checked unlink as normal scratch world placement.
        if not drop or not api.editablePreview(self) or self:getContainer()~=inv or self:isWorn()
            or owner.getVehicle and owner:getVehicle() then return end
        local square=owner:getSquare()
        if not square or not api.canUnloadResource(square,self) then return end
        if square:AddWorldInventoryItem(self,ZombRand(100)/100,ZombRand(100)/100,0)==self then
            api.fire('OnContainerUpdate')
        end
    end
    function item:setCondition(value,sound)
        if not api.editablePreview(self) then return end
        condition(self,value,sound)
        if sound~=nil or value>0 then return end
        self:setBroken(true)
        local inv=self:getContainer()
        if api.isScratchContainer(inv) then inv:setDrawDirty(true) end
        if self:isRemoveOnBroken() then self:Unwear(true) end
    end
    function item:Use(...)
        if not api.editablePreview(self) then return end
        if select('#',...)==2 and self:getCurrentUses()<=1 then self:Unwear() end
        return use(self,...)
    end
    if item.family=='clothing' then
        function item:update()
            if api.editablePreview(self) and self:isActivated() and not self:isWorn() then
                self:setActivated(false)
            end
        end
    end
end
local function materialize(registry,fraction,first,palette)
    if not registry or registry<0 or registry>65535 or registry%1~=0 then return nil end
    local row=build(api,registry,allocate(),clock:getWorldAgeHours())
    if not row then return nil end
    local item=api.itemSnapshot(row)
    previews[item]=item[1]
    if item.food and item.updateAge then
        item.OnAddedToContainer=api.previewFoodMove
        item.OnBeforeRemoveFromContainer=api.previewFoodMove
    end
    if item[14] then api.previewBag(item) end
    if item.family=='animal' then api.bindAnimalItem(item) end
    if item.visual then api.visualSnapshot(item) end
    if item.radio then api.radioSnapshot(item) end
    if item.entries then api.mapSymbols(item.entries) end
    if api.previewGarment then
        api.previewGarment(item)
        wearActions(item)
    end
    if api.moveablePreview then api.moveablePreview(item) end
    item.itemCount=item:getCount()
    if item.fluid then api.fluidSnapshot(item.fluid,item) end
    if item.drain then item:setCurrentUses(uses(item:getMaxUses(),fraction or 1)) end
    if type(palette)=='string' and (item:IsClothing() or item.family=='alarmclockclothing') then
        item.palette=palette
        local name=icon(item:getScriptItem())
        if name then item:setTexture(texture(name:gsub('%.png','')..'_'..palette)) end
    end
    api.firstCreation(item,first~=false)
    if first~=false and api.configureItemOnCreate then api.configureItemOnCreate(item) end
    local script=item:getScriptItem()
    local kind=script and script[16] and script[16].publication
    local outfitSeed=OutfitRNG and OutfitRNG.getSeed()
    if outfitSeed then OutfitRNG.setSeed(Rand.Next(2147483647)) end
    item:synchWithVisual()
    if outfitSeed then OutfitRNG.setSeed(outfitSeed) end
    local created=item.food and item:getLuaCreate()
    if created=='Fishing.onCreateFish' or created=='Fishing.onCreateChum' then
        item:setInitialised(true)
        if created=='Fishing.onCreateFish' then fishing.onCreateFish(item)
        else fishing.onCreateChum(item) end
    elseif kind and callbacks[kind] then
        item:setInitialised(true)
        if callbacks[kind](item)==false then
            api.releasePreviewEntity(item)
            previews[item]=nil
            return nil
        end
    elseif not item:isInitialised() then
        item:initialiseItem()
    end
    return item
end
function scripts:InstanceItem(param,first)
    return materialize(self[1],1,first,param)
end
local function create(name,delta,base)
    if type(name)=='number' then return materialize(name,1,false) end
    if type(name)=='table' and name.itemType then name=name:toString() end
    if type(name)~='string' then return nil end
    local sprite
    if name:sub(1,10)=='Moveables.' and name:lower()~='moveables.moveable' then
        sprite=name:match('^Moveables%.([^%.]+)')
        if not sprite or #sprite>32767 then return nil end
        name='Moveables.Moveable'
    end
    local s=manager:FindItem(name,base~=false)
    local empty=false
    if not s and name:sub(-5)=='Empty' then
        s=InventoryItemFactory.getItem(name,base~=false)
        empty=s and not (s.containsComponent and ComponentType and s:containsComponent(ComponentType.Durability))
    end
    if not s then return nil end
    local item=materialize(s[1],delta)
    if item and empty then
        if not item.fluid then return nil end
        item.fluid:Empty()
    end
    if item and sprite then
        if not item:isItemType(ItemType.MOVEABLE) or not item.ReadFromWorldSprite then return nil end
        item[3]=sprite
        item:ReadFromWorldSprite(sprite)
    end
    return item
end
local function copyAppearance(value,item)
    local source,target=value:getVisual(),item:getVisual()
    if source and target and target.setTint then
        local model=value:getClothingItem()
        target:setTint(source:getTint(model))
        target:setBaseTexture(source:getBaseTexture() or -1)
        target:setTextureChoice(source:getTextureChoice() or -1)
        if source.getDecal then target:setDecal(source:getDecal(model)) end
        if api.editablePreview(value) and source.copyBlood then
            target:copyDirt(source)
            target:copyBlood(source)
            target:copyHoles(source)
            target:copyPatches(source)
        end
    end
    if item:IsInventoryContainer() and value:IsInventoryContainer() then
        if not item:getItemContainer():takeItemsFrom(value:getItemContainer()) then return false end
        local definition=value:getScriptItem()
        if definition and value:getName()~=definition:getDisplayName() then item:setName(value:getName()) end
    end
    item:setColor(value:getColor())
    if value.copyPatchesTo and item:IsClothing() and item.setWetness then
        value:copyPatchesTo(item)
        item:setWetness(value:getWetness())
    end
    if item.family=='alarmclockclothing' and value.family=='alarmclockclothing' then
        item:setAlarmSet(value:isAlarmSet())
        item:setHour(value:getHour())
        item:setMinute(value:getMinute())
        if api.editablePreview(value) then value:setAlarmSet(false) end
    end
    item:setConditionNoSound(value:getCondition())
    item:setFavorite(value:isFavorite())
    if value:hasModData() then item:copyModData(value:getModData()) end
    item:synchWithVisual()
    return true
end
-- Ordinary registered snapshots never enter this map. New raw values
-- share methods, but retain a separate field image and subtype per owner.
local leafImages=setmetatable({},{__mode='k'})
function api.matchesPreviewLeaf(value,ignore)
    local record=leafImages[value]
    return access.matchesLeaf(value,record~=nil and record.class=='leaf',not not ignore)
end
local baseMethods,leafMethods,partMethods={},{},{}
local function image(item,kind,writing)
    local fields=leafImages[item]
    assert(fields and (kind=='base' or kind==fields.class),'invalid preview receiver')
    if writing then
        assert(api.editablePreview(item) and not (api.inResource and api.inResource(item))
            and not (api.hasCraftReservations and api.hasCraftReservations(item)),
            'preview cannot be modified')
    end
    return fields
end
local function getter(kind,field,read)
    return function(item,...)
        assert(select('#',...)==0,'unavailable item overload')
        local fields=image(item,kind,false)
        return read(fields[field])
    end
end
local function setter(kind,field,write,ty)
    return function(item,value)
        local fields=image(item,kind,true)
        if ty=='I' then
            assert(type(value)=='number' and value%1==0 and value>=-2147483648 and value<=2147483647)
        elseif ty=='F' then
            assert(type(value)=='number' and math.abs(value)<=3.4028234663852886e38)
        elseif ty=='Z' then
            assert(type(value)=='boolean')
        elseif ty=='text' then
            assert(value==nil or type(value)=='string')
        elseif ty=='object' then
            assert(value==nil or type(value)=='table')
        elseif ty=='part' then
            assert(value==nil or leafImages[value] and leafImages[value].class=='part' and api.editablePreview(value))
        else
            assert(value==nil or type(value)=='table' and value.size and value.get and value.add)
        end
        fields[field]=write(fields[field],value)
    end
end
baseMethods.canBeRemote=getter('base','canBeRemote',access.base.canBeRemote)
baseMethods.getCurrentAmmoCount=getter('base','currentAmmoCount',access.base.getCurrentAmmoCount)
baseMethods.getGunType=getter('base','gunType',access.base.getGunType)
baseMethods.getAmmoType=getter('base','ammoType',access.base.getAmmoType)
baseMethods.getMaxAmmo=getter('base','maxAmmo',access.base.getMaxAmmo)
baseMethods.getRemoteControlID=getter('base','remoteControlId',access.base.getRemoteControlID)
baseMethods.getRemoteRange=getter('base','remoteRange',access.base.getRemoteRange)
baseMethods.isRemoteController=getter('base','remoteController',access.base.isRemoteController)
baseMethods.setCanBeRemote=setter('base','canBeRemote',access.base.setCanBeRemote,'Z')
baseMethods.setAmmoType=setter('base','ammoType',access.base.setAmmoType,'object')
baseMethods.setCurrentAmmoCount=setter('base','currentAmmoCount',access.base.setCurrentAmmoCount,'I')
baseMethods.setMaxAmmo=setter('base','maxAmmo',access.base.setMaxAmmo,'I')
baseMethods.setRemoteControlID=setter('base','remoteControlId',access.base.setRemoteControlID,'I')
baseMethods.setRemoteController=setter('base','remoteController',access.base.setRemoteController,'Z')
baseMethods.setRemoteRange=setter('base','remoteRange',access.base.setRemoteRange,'I')
leafMethods.canBePlaced=getter('leaf','canBePlaced',access.leaf.canBePlaced)
leafMethods.getActiveLight=getter('leaf','activeLight',access.leaf.getActiveLight)
leafMethods.getActiveSight=getter('leaf','activeSight',access.leaf.getActiveSight)
leafMethods.getAimingPerkCritModifier=getter('leaf','aimingPerkCritModifier',access.leaf.getAimingPerkCritModifier)
leafMethods.getAimingPerkHitChanceModifier=getter('leaf','aimingPerkHitChanceModifier',access.leaf.getAimingPerkHitChanceModifier)
leafMethods.getAimingPerkMinAngleModifier=getter('leaf','aimingPerkMinAngleModifier',access.leaf.getAimingPerkMinAngleModifier)
leafMethods.getAimingPerkRangeModifier=getter('leaf','aimingPerkRangeModifier',access.leaf.getAimingPerkRangeModifier)
leafMethods.getAimingTime=getter('leaf','aimingTime',access.leaf.getAimingTime)
leafMethods.getAllWeaponParts=getter('leaf','attachmentList',access.leaf.getAllWeaponParts)
leafMethods.getAmmoBox=getter('leaf','ammoBox',access.leaf.getAmmoBox)
leafMethods.getAmmoPerShoot=getter('leaf','ammoPerShoot',access.leaf.getAmmoPerShoot)
leafMethods.getBaseSpeed=getter('leaf','baseSpeed',access.leaf.getBaseSpeed)
leafMethods.getBloodLevel=getter('leaf','bloodLevel',access.leaf.getBloodLevel)
leafMethods.getBulletOutSound=getter('leaf','bulletOutSound',access.leaf.getBulletOutSound)
leafMethods.getClickSound=getter('leaf','clickSound',access.leaf.getClickSound)
leafMethods.getClipSize=getter('leaf','clipSize',access.leaf.getClipSize)
leafMethods.getConditionLowerChance=getter('leaf','conditionLowerChance',access.leaf.getConditionLowerChance)
leafMethods.getCyclicRateMultiplier=getter('leaf','cyclicRateMultiplier',access.leaf.getCyclicRateMultiplier)
leafMethods.getDamageCategory=getter('leaf','damageCategory',access.leaf.getDamageCategory)
leafMethods.getDoSwingBeforeImpact=getter('leaf','doSwingBeforeImpact',access.leaf.getDoSwingBeforeImpact)
leafMethods.getDoorHitSound=getter('leaf','doorHitSound',access.leaf.getDoorHitSound)
leafMethods.getEnduranceMod=getter('leaf','enduranceMod',access.leaf.getEnduranceMod)
leafMethods.getExplosionDuration=getter('leaf','explosionDuration',access.leaf.getExplosionDuration)
leafMethods.getExplosionPower=getter('leaf','explosionPower',access.leaf.getExplosionPower)
leafMethods.getExplosionRange=getter('leaf','explosionRange',access.leaf.getExplosionRange)
leafMethods.getExplosionTimer=getter('leaf','explosionTimer',access.leaf.getExplosionTimer)
leafMethods.getExtraDamage=getter('leaf','extraDamage',access.leaf.getExtraDamage)
leafMethods.getFireMode=getter('leaf','fireMode',access.leaf.getFireMode)
leafMethods.getFireModePossibilities=getter('leaf','fireModePossibilities',access.leaf.getFireModePossibilities)
leafMethods.getFireRange=getter('leaf','fireRange',access.leaf.getFireRange)
leafMethods.getFireStartingChance=getter('leaf','fireStartingChance',access.leaf.getFireStartingChance)
leafMethods.getFireStartingEnergy=getter('leaf','fireStartingEnergy',access.leaf.getFireStartingEnergy)
leafMethods.getHitChance=getter('leaf','hitChance',access.leaf.getHitChance)
leafMethods.getHitFloorSound=getter('leaf','hitFloorSound',access.leaf.getHitFloorSound)
leafMethods.getImpactSound=getter('leaf','impactSound',access.leaf.getImpactSound)
leafMethods.getJamGunChance=getter('leaf','jamGunChance',access.leaf.getJamGunChance)
leafMethods.getKnockdownMod=getter('leaf','knockdownMod',access.leaf.getKnockdownMod)
leafMethods.getMagazineType=getter('leaf','magazineType',access.leaf.getMagazineType)
leafMethods.getMaxAngle=getter('leaf','maxAngle',access.leaf.getMaxAngle)
leafMethods.getMaxHitCount=getter('leaf','maxHitCount',access.leaf.getMaxHitCount)
leafMethods.getMaxRange=getter('leaf','maxRange',access.leaf.getMaxRange)
leafMethods.getMaxSightRange=getter('leaf','maxSightRange',access.leaf.getMaxSightRange)
leafMethods.getMinAngle=getter('leaf','minAngle',access.leaf.getMinAngle)
leafMethods.getMinDamage=getter('leaf','minDamage',access.leaf.getMinDamage)
leafMethods.getMinRange=getter('leaf','minRange',access.leaf.getMinRange)
leafMethods.getMinRangeRanged=getter('leaf','minRangeRanged',access.leaf.getMinRangeRanged)
leafMethods.getMinSightRange=getter('leaf','minSightRange',access.leaf.getMinSightRange)
leafMethods.getMinimumSwingTime=getter('leaf','minimumSwingTime',access.leaf.getMinimumSwingTime)
leafMethods.getModelWeaponPart=getter('leaf','modelWeaponPart',access.leaf.getModelWeaponPart)
leafMethods.getMuzzleFlashModelKey=getter('leaf','muzzleFlashModelKey',access.leaf.getMuzzleFlashModelKey)
leafMethods.getNoiseFactor=getter('leaf','noiseFactor',access.leaf.getNoiseFactor)
leafMethods.getNoiseRange=getter('leaf','noiseRange',access.leaf.getNoiseRange)
leafMethods.getOriginalWeaponSprite=getter('leaf','originalWeaponSprite',access.leaf.getOriginalWeaponSprite)
leafMethods.getOtherBoost=getter('leaf','otherBoost',access.leaf.getOtherBoost)
leafMethods.getPhysicsObject=getter('leaf','physicsObject',access.leaf.getPhysicsObject)
leafMethods.getPlacedSprite=getter('leaf','placedSprite',access.leaf.getPlacedSprite)
leafMethods.getProjectileCount=getter('leaf','projectileCount',access.leaf.getProjectileCount)
leafMethods.getProjectileSpread=getter('leaf','projectileSpread',access.leaf.getProjectileSpread)
leafMethods.getProjectileWeightCenter=getter('leaf','projectileWeightCenter',access.leaf.getProjectileWeightCenter)
leafMethods.getPushBackMod=getter('leaf','pushBackMod',access.leaf.getPushBackMod)
leafMethods.getRackSound=getter('leaf','rackSound',access.leaf.getRackSound)
leafMethods.getRecoilDelay=getter('leaf','recoilDelay',access.leaf.getRecoilDelay)
leafMethods.getReloadTime=getter('leaf','reloadTime',access.leaf.getReloadTime)
leafMethods.getRunAnim=getter('leaf','runAnim',access.leaf.getRunAnim)
leafMethods.getSensorRange=getter('leaf','sensorRange',access.leaf.getSensorRange)
leafMethods.getShellFallSound=getter('leaf','shellFallSound',access.leaf.getShellFallSound)
leafMethods.getSmokeRange=getter('leaf','smokeRange',access.leaf.getSmokeRange)
leafMethods.getSoundGain=getter('leaf','soundGain',access.leaf.getSoundGain)
leafMethods.getSoundRadius=getter('leaf','soundRadius',access.leaf.getSoundRadius)
leafMethods.getSoundVolume=getter('leaf','soundVolume',access.leaf.getSoundVolume)
leafMethods.getSpentRoundCount=getter('leaf','spentRoundCount',access.leaf.getSpentRoundCount)
leafMethods.getSplatNumber=getter('leaf','splatNumber',access.leaf.getSplatNumber)
leafMethods.getSplatSize=getter('leaf','splatSize',access.leaf.getSplatSize)
leafMethods.getSubCategory=getter('leaf','subCategory',access.leaf.getSubCategory)
leafMethods.getSwingSound=getter('leaf','swingSound',access.leaf.getSwingSound)
leafMethods.getSwingTime=getter('leaf','swingTime',access.leaf.getSwingTime)
leafMethods.getToHitModifier=getter('leaf','toHitModifier',access.leaf.getToHitModifier)
leafMethods.getTriggerExplosionTimer=getter('leaf','triggerExplosionTimer',access.leaf.getTriggerExplosionTimer)
leafMethods.getWeaponSpritesByIndex=getter('leaf','weaponSpritesByIndex',access.leaf.getWeaponSpritesByIndex)
leafMethods.getWeaponReloadType=getter('leaf','weaponReloadType',access.leaf.getWeaponReloadType)
leafMethods.getZombieHitSound=getter('leaf','hitSound',access.leaf.getZombieHitSound)
leafMethods.haveChamber=getter('leaf','haveChamber',access.leaf.haveChamber)
leafMethods.isAimedFirearm=getter('leaf','isAimedFirearm',access.leaf.isAimedFirearm)
leafMethods.isAimedHandWeapon=getter('leaf','isAimedHandWeapon',access.leaf.isAimedHandWeapon)
leafMethods.isAlwaysKnockdown=getter('leaf','alwaysKnockdown',access.leaf.isAlwaysKnockdown)
leafMethods.isAngleFalloff=getter('leaf','angleFalloff',access.leaf.isAngleFalloff)
leafMethods.isCanBarracade=getter('leaf','canBarricade',access.leaf.isCanBarracade)
leafMethods.isCantAttackWithLowestEndurance=getter('leaf','cantAttackWithLowestEndurance',access.leaf.isCantAttackWithLowestEndurance)
leafMethods.isContainsClip=getter('leaf','containsClip',access.leaf.isContainsClip)
leafMethods.isDamageMakeHole=getter('leaf','damageMakeHole',access.leaf.isDamageMakeHole)
leafMethods.isExplosive=getter('leaf','isExplosive',access.leaf.isExplosive)
leafMethods.isInsertAllBulletsReload=getter('leaf','insertAllBulletsReload',access.leaf.isInsertAllBulletsReload)
leafMethods.isJammed=getter('leaf','isJammed',access.leaf.isJammed)
leafMethods.isKnockBackOnNoDeath=getter('leaf','knockBackOnNoDeath',access.leaf.isKnockBackOnNoDeath)
leafMethods.isMelee=getter('leaf','isMelee',access.leaf.isMelee)
leafMethods.isMultipleHitConditionAffected=getter('leaf','multipleHitConditionAffected',access.leaf.isMultipleHitConditionAffected)
leafMethods.isOtherHandUse=getter('leaf','otherHandUse',access.leaf.isOtherHandUse)
leafMethods.isPiercingBullets=getter('leaf','piercingBullets',access.leaf.isPiercingBullets)
leafMethods.isRackAfterShoot=getter('leaf','rackAfterShoot',access.leaf.isRackAfterShoot)
leafMethods.isRangeFalloff=getter('leaf','rangeFalloff',access.leaf.isRangeFalloff)
leafMethods.isRanged=getter('leaf','ranged',access.leaf.isRanged)
leafMethods.isRoundChambered=getter('leaf','roundChambered',access.leaf.isRoundChambered)
leafMethods.isShareEndurance=getter('leaf','shareEndurance',access.leaf.isShareEndurance)
leafMethods.isSpentRoundChambered=getter('leaf','spentRoundChambered',access.leaf.isSpentRoundChambered)
leafMethods.isSplatBloodOnNoDeath=getter('leaf','splatBloodOnNoDeath',access.leaf.isSplatBloodOnNoDeath)
leafMethods.isUseEndurance=getter('leaf','useEndurance',access.leaf.isUseEndurance)
leafMethods.isUseSelf=getter('leaf','useSelf',access.leaf.isUseSelf)
leafMethods.setActiveLight=setter('leaf','activeLight',access.leaf.setActiveLight,'part')
leafMethods.setActiveSight=setter('leaf','activeSight',access.leaf.setActiveSight,'part')
leafMethods.setAimingPerkCritModifier=setter('leaf','aimingPerkCritModifier',access.leaf.setAimingPerkCritModifier,'I')
leafMethods.setAimingPerkHitChanceModifier=setter('leaf','aimingPerkHitChanceModifier',access.leaf.setAimingPerkHitChanceModifier,'F')
leafMethods.setAimingPerkMinAngleModifier=setter('leaf','aimingPerkMinAngleModifier',access.leaf.setAimingPerkMinAngleModifier,'F')
leafMethods.setAimingPerkRangeModifier=setter('leaf','aimingPerkRangeModifier',access.leaf.setAimingPerkRangeModifier,'F')
leafMethods.setAimingTime=setter('leaf','aimingTime',access.leaf.setAimingTime,'I')
leafMethods.setAlwaysKnockdown=setter('leaf','alwaysKnockdown',access.leaf.setAlwaysKnockdown,'Z')
leafMethods.setAmmoBox=setter('leaf','ammoBox',access.leaf.setAmmoBox,'text')
leafMethods.setAmmoPerShoot=setter('leaf','ammoPerShoot',access.leaf.setAmmoPerShoot,'I')
leafMethods.setAngleFalloff=setter('leaf','angleFalloff',access.leaf.setAngleFalloff,'Z')
leafMethods.setBaseSpeed=setter('leaf','baseSpeed',access.leaf.setBaseSpeed,'F')
leafMethods.setBulletOutSound=setter('leaf','bulletOutSound',access.leaf.setBulletOutSound,'text')
leafMethods.setCanBarracade=setter('leaf','canBarricade',access.leaf.setCanBarracade,'Z')
leafMethods.setCanBePlaced=setter('leaf','canBePlaced',access.leaf.setCanBePlaced,'Z')
leafMethods.setCanBeReused=setter('leaf','canBeReused',access.leaf.setCanBeReused,'Z')
leafMethods.setCantAttackWithLowestEndurance=setter('leaf','cantAttackWithLowestEndurance',access.leaf.setCantAttackWithLowestEndurance,'Z')
leafMethods.setClickSound=setter('leaf','clickSound',access.leaf.setClickSound,'text')
leafMethods.setClipSize=setter('leaf','clipSize',access.leaf.setClipSize,'I')
leafMethods.setConditionLowerChance=setter('leaf','conditionLowerChance',access.leaf.setConditionLowerChance,'I')
leafMethods.setCriticalChance=setter('leaf','criticalChance',access.leaf.setCriticalChance,'F')
leafMethods.setCriticalDamageMultiplier=setter('leaf','criticalDamageMultiplier',access.leaf.setCriticalDamageMultiplier,'F')
leafMethods.setCyclicRateMultiplier=setter('leaf','cyclicRateMultiplier',access.leaf.setCyclicRateMultiplier,'F')
leafMethods.setDamageCategory=setter('leaf','damageCategory',access.leaf.setDamageCategory,'text')
leafMethods.setDamageMakeHole=setter('leaf','damageMakeHole',access.leaf.setDamageMakeHole,'Z')
leafMethods.setDoSwingBeforeImpact=setter('leaf','doSwingBeforeImpact',access.leaf.setDoSwingBeforeImpact,'F')
leafMethods.setDoorDamage=setter('leaf','doorDamage',access.leaf.setDoorDamage,'I')
leafMethods.setDoorHitSound=setter('leaf','doorHitSound',access.leaf.setDoorHitSound,'text')
leafMethods.setEnduranceMod=setter('leaf','enduranceMod',access.leaf.setEnduranceMod,'F')
leafMethods.setExplosionDuration=setter('leaf','explosionDuration',access.leaf.setExplosionDuration,'I')
leafMethods.setExplosionPower=setter('leaf','explosionPower',access.leaf.setExplosionPower,'I')
leafMethods.setExplosionRange=setter('leaf','explosionRange',access.leaf.setExplosionRange,'I')
leafMethods.setExplosionTimer=setter('leaf','explosionTimer',access.leaf.setExplosionTimer,'I')
leafMethods.setExtraDamage=setter('leaf','extraDamage',access.leaf.setExtraDamage,'F')
leafMethods.setFireMode=setter('leaf','fireMode',access.leaf.setFireMode,'text')
leafMethods.setFireModePossibilities=setter('leaf','fireModePossibilities',access.leaf.setFireModePossibilities,'list')
leafMethods.setFireRange=setter('leaf','fireRange',access.leaf.setFireRange,'I')
leafMethods.setFireStartingChance=setter('leaf','fireStartingChance',access.leaf.setFireStartingChance,'I')
leafMethods.setFireStartingEnergy=setter('leaf','fireStartingEnergy',access.leaf.setFireStartingEnergy,'I')
leafMethods.setHaveChamber=setter('leaf','haveChamber',access.leaf.setHaveChamber,'Z')
leafMethods.setHitChance=setter('leaf','hitChance',access.leaf.setHitChance,'I')
leafMethods.setHitFloorSound=setter('leaf','hitFloorSound',access.leaf.setHitFloorSound,'text')
leafMethods.setImpactSound=setter('leaf','impactSound',access.leaf.setImpactSound,'text')
leafMethods.setInsertAllBulletsReload=setter('leaf','insertAllBulletsReload',access.leaf.setInsertAllBulletsReload,'Z')
leafMethods.setJamGunChance=setter('leaf','jamGunChance',access.leaf.setJamGunChance,'F')
leafMethods.setKnockBackOnNoDeath=setter('leaf','knockBackOnNoDeath',access.leaf.setKnockBackOnNoDeath,'Z')
leafMethods.setKnockdownMod=setter('leaf','knockdownMod',access.leaf.setKnockdownMod,'F')
leafMethods.setMagazineType=setter('leaf','magazineType',access.leaf.setMagazineType,'text')
leafMethods.setMaxAngle=setter('leaf','maxAngle',access.leaf.setMaxAngle,'F')
leafMethods.setMaxDamage=setter('leaf','maxDamage',access.leaf.setMaxDamage,'F')
leafMethods.setMaxHitCount=setter('leaf','maxHitCount',access.leaf.setMaxHitCount,'I')
leafMethods.setMaxRange=setter('leaf','maxRange',access.leaf.setMaxRange,'F')
leafMethods.setMaxSightRange=setter('leaf','maxSightRange',access.leaf.setMaxSightRange,'F')
leafMethods.setMinAngle=setter('leaf','minAngle',access.leaf.setMinAngle,'F')
leafMethods.setMinDamage=setter('leaf','minDamage',access.leaf.setMinDamage,'F')
leafMethods.setMinRange=setter('leaf','minRange',access.leaf.setMinRange,'F')
leafMethods.setMinSightRange=setter('leaf','minSightRange',access.leaf.setMinSightRange,'F')
leafMethods.setMinimumSwingTime=setter('leaf','minimumSwingTime',access.leaf.setMinimumSwingTime,'F')
leafMethods.setMuzzleFlashModelKey=setter('leaf','muzzleFlashModelKey',access.leaf.setMuzzleFlashModelKey,'object')
leafMethods.setModelWeaponPart=setter('leaf','modelWeaponPart',access.leaf.setModelWeaponPart,'list')
leafMethods.setMultipleHitConditionAffected=setter('leaf','multipleHitConditionAffected',access.leaf.setMultipleHitConditionAffected,'Z')
leafMethods.setNoiseFactor=setter('leaf','noiseFactor',access.leaf.setNoiseFactor,'F')
leafMethods.setNoiseRange=setter('leaf','noiseRange',access.leaf.setNoiseRange,'I')
leafMethods.setOriginalWeaponSprite=setter('leaf','originalWeaponSprite',access.leaf.setOriginalWeaponSprite,'text')
leafMethods.setOtherBoost=setter('leaf','otherBoost',access.leaf.setOtherBoost,'F')
leafMethods.setOtherHandUse=setter('leaf','otherHandUse',access.leaf.setOtherHandUse,'Z')
leafMethods.setOtherHandRequire=setter('leaf','otherHandRequire',access.leaf.setOtherHandRequire,'object')
leafMethods.setPhysicsObject=setter('leaf','physicsObject',access.leaf.setPhysicsObject,'text')
leafMethods.setPiercingBullets=setter('leaf','piercingBullets',access.leaf.setPiercingBullets,'Z')
leafMethods.setPlacedSprite=setter('leaf','placedSprite',access.leaf.setPlacedSprite,'text')
leafMethods.setProjectileCount=setter('leaf','projectileCount',access.leaf.setProjectileCount,'I')
leafMethods.setProjectileSpread=setter('leaf','projectileSpread',access.leaf.setProjectileSpread,'F')
leafMethods.setProjectileWeightCenter=setter('leaf','projectileWeightCenter',access.leaf.setProjectileWeightCenter,'F')
leafMethods.setPushBackMod=setter('leaf','pushBackMod',access.leaf.setPushBackMod,'F')
leafMethods.setRackAfterShoot=setter('leaf','rackAfterShoot',access.leaf.setRackAfterShoot,'Z')
leafMethods.setRackSound=setter('leaf','rackSound',access.leaf.setRackSound,'text')
leafMethods.setRangeFalloff=setter('leaf','rangeFalloff',access.leaf.setRangeFalloff,'Z')
leafMethods.setRanged=setter('leaf','ranged',access.leaf.setRanged,'Z')
leafMethods.setRecoilDelay=setter('leaf','recoilDelay',access.leaf.setRecoilDelay,'I')
leafMethods.setReloadTime=setter('leaf','reloadTime',access.leaf.setReloadTime,'I')
leafMethods.setSensorRange=setter('leaf','sensorRange',access.leaf.setSensorRange,'I')
leafMethods.setShareEndurance=setter('leaf','shareEndurance',access.leaf.setShareEndurance,'Z')
leafMethods.setShellFallSound=setter('leaf','shellFallSound',access.leaf.setShellFallSound,'text')
leafMethods.setSmokeRange=setter('leaf','smokeRange',access.leaf.setSmokeRange,'I')
leafMethods.setSoundGain=setter('leaf','soundGain',access.leaf.setSoundGain,'F')
leafMethods.setSoundRadius=setter('leaf','soundRadius',access.leaf.setSoundRadius,'I')
leafMethods.setSoundVolume=setter('leaf','soundVolume',access.leaf.setSoundVolume,'I')
leafMethods.setSplatBloodOnNoDeath=setter('leaf','splatBloodOnNoDeath',access.leaf.setSplatBloodOnNoDeath,'Z')
leafMethods.setSplatNumber=setter('leaf','splatNumber',access.leaf.setSplatNumber,'I')
leafMethods.setSubCategory=setter('leaf','subCategory',access.leaf.setSubCategory,'text')
leafMethods.setSwingSound=setter('leaf','swingSound',access.leaf.setSwingSound,'text')
leafMethods.setSwingTime=setter('leaf','swingTime',access.leaf.setSwingTime,'F')
leafMethods.setToHitModifier=setter('leaf','toHitModifier',access.leaf.setToHitModifier,'F')
leafMethods.setTreeDamage=setter('leaf','treeDamage',access.leaf.setTreeDamage,'I')
leafMethods.setTriggerExplosionTimer=setter('leaf','triggerExplosionTimer',access.leaf.setTriggerExplosionTimer,'I')
leafMethods.setUseEndurance=setter('leaf','useEndurance',access.leaf.setUseEndurance,'Z')
leafMethods.setUseSelf=setter('leaf','useSelf',access.leaf.setUseSelf,'Z')
leafMethods.setWeaponCategories=setter('leaf','weaponCategories',access.leaf.setWeaponCategories,'list')
leafMethods.setWeaponLength=setter('leaf','weaponLength',access.leaf.setWeaponLength,'F')
leafMethods.setWeaponReloadType=setter('leaf','weaponReloadType',access.leaf.setWeaponReloadType,'object')
leafMethods.setWeaponSprite=setter('leaf','weaponSprite',access.leaf.setWeaponSprite,'text')
leafMethods.setWeaponSpritesByIndex=setter('leaf','weaponSpritesByIndex',access.leaf.setWeaponSpritesByIndex,'list')
leafMethods.setZombieHitSound=setter('leaf','hitSound',access.leaf.setZombieHitSound,'text')
partMethods.getAimingTime=getter('part','aimingTime',access.part.getAimingTime)
partMethods.getAngle=getter('part','angle',access.part.getAngle)
partMethods.getClipSize=getter('part','clipSize',access.part.getClipSize)
partMethods.getDamage=getter('part','damage',access.part.getDamage)
partMethods.getHitChance=getter('part','hitChance',access.part.getHitChance)
partMethods.getLowLightBonus=getter('part','lowLightBonus',access.part.getLowLightBonus)
partMethods.getMaxRange=getter('part','maxRange',access.part.getMaxRange)
partMethods.getMaxSightRange=getter('part','maxSightRange',access.part.getMaxSightRange)
partMethods.getMinRangeRanged=getter('part','minRangeRanged',access.part.getMinRangeRanged)
partMethods.getMinSightRange=getter('part','minSightRange',access.part.getMinSightRange)
partMethods.getMountOn=getter('part','mountOn',access.part.getMountOn)
partMethods.getPartType=getter('part','partType',access.part.getPartType)
partMethods.getRecoilDelay=getter('part','recoilDelay',access.part.getRecoilDelay)
partMethods.getReloadTime=getter('part','reloadTime',access.part.getReloadTime)
partMethods.getSpreadModifier=getter('part','spreadModifier',access.part.getSpreadModifier)
partMethods.getWeightModifier=getter('part','weightModifier',access.part.getWeightModifier)
partMethods.setAimingTime=setter('part','aimingTime',access.part.setAimingTime,'I')
partMethods.setAngle=setter('part','angle',access.part.setAngle,'F')
partMethods.setCanAttachCallback=setter('part','canAttachCallback',access.part.setCanAttachCallback,'text')
partMethods.setCanDetachCallback=setter('part','canDetachCallback',access.part.setCanDetachCallback,'text')
partMethods.setClipSize=setter('part','clipSize',access.part.setClipSize,'I')
partMethods.setDamage=setter('part','damage',access.part.setDamage,'F')
partMethods.setHitChance=setter('part','hitChance',access.part.setHitChance,'I')
partMethods.setLowLightBonus=setter('part','lowLightBonus',access.part.setLowLightBonus,'F')
partMethods.setMaxRange=setter('part','maxRange',access.part.setMaxRange,'F')
partMethods.setMaxSightRange=setter('part','maxSightRange',access.part.setMaxSightRange,'F')
partMethods.setMinRangeRanged=setter('part','minRangeRanged',access.part.setMinRangeRanged,'F')
partMethods.setMinSightRange=setter('part','minSightRange',access.part.setMinSightRange,'F')
partMethods.setOnAttachCallback=setter('part','onAttachCallback',access.part.setOnAttachCallback,'text')
partMethods.setOnDetachCallback=setter('part','onDetachCallback',access.part.setOnDetachCallback,'text')
partMethods.setPartType=setter('part','partType',access.part.setPartType,'text')
partMethods.setRecoilDelay=setter('part','recoilDelay',access.part.setRecoilDelay,'F')
partMethods.setReloadTime=setter('part','reloadTime',access.part.setReloadTime,'I')
partMethods.setSpreadModifier=setter('part','spreadModifier',access.part.setSpreadModifier,'F')
partMethods.setUseDelta=setter('part','useDelta',access.part.setUseDelta,'F')
partMethods.setWeightModifier=setter('part','weightModifier',access.part.setWeightModifier,'F')
function baseMethods:IsWeapon() image(self,'base') return access.base.IsWeapon() end
function leafMethods:IsWeapon() image(self,'leaf') return access.leaf.IsWeapon() end
function leafMethods:getAimingMod() image(self,'leaf') return access.leaf.getAimingMod() end
function leafMethods:isAimed() return access.leaf.isAimed(image(self,'leaf')) end
function leafMethods:usesExternalMagazine()
    image(self,'leaf')
    return access.leaf.usesExternalMagazine(self)
end
function leafMethods:isInstantExplosion() return access.leaf.isInstantExplosion(image(self,'leaf'),self) end
function leafMethods:isReloadable(actor)
    image(self,'leaf')
    return access.leaf.isReloadable(self,actor)
end
function leafMethods:isSelectFire()
    return access.leaf.isSelectFire(image(self,'leaf').fireModePossibilities)
end
function leafMethods:setContainsClip(value)
    assert(type(value)=='boolean')
    access.leaf.setContainsClip(image(self,'leaf',true),self,value)
end
function leafMethods:setRoundChambered(value)
    assert(type(value)=='boolean')
    access.leaf.setRoundChambered(image(self,'leaf',true),value)
end
function leafMethods:setBloodLevel(value)
    assert(type(value)=='number')
    access.leaf.setBloodLevel(image(self,'leaf',true),value)
end
function leafMethods:canBeActivated()
    local fields=image(self,'leaf')
    return access.derived.canBeActivated(self,fields,items)
end
function leafMethods:canEmitLight()
    local fields=image(self,'leaf')
    return access.derived.canEmitLight(self,fields,items)
end
local simple_getAllWeaponParts=leafMethods.getAllWeaponParts
function leafMethods:getAllWeaponParts(...)
    if select('#',...)==0 then return simple_getAllWeaponParts(self) end
    assert(select('#',...)==1,'invalid item argument count')
    local value=(...)
    local fields=image(self,'leaf')
    return access.derived.getAllWeaponParts(self,fields,items,value)
end
function leafMethods:getCriticalChance()
    local fields=image(self,'leaf')
    return access.derived.getCriticalChance(self,fields,items)
end
function leafMethods:getCriticalDamageMultiplier()
    local fields=image(self,'leaf')
    return access.derived.getCriticalDamageMultiplier(self,fields,items)
end
function partMethods:getCurrentUsesFloat()
    local fields=image(self,'part')
    return access.derived.getCurrentUsesFloat(self,fields,items)
end
function leafMethods:getDoorDamage()
    local fields=image(self,'leaf')
    return access.derived.getDoorDamage(self,fields,items)
end
function leafMethods:getLightDistance()
    local fields=image(self,'leaf')
    return access.derived.getLightDistance(self,fields,items)
end
function leafMethods:getLightStrength()
    local fields=image(self,'leaf')
    return access.derived.getLightStrength(self,fields,items)
end
function leafMethods:getWeight()
    local fields=image(self,'leaf')
    return access.derived.getWeight(self,fields,items)
end
function leafMethods:getEffectiveWeight()
    local fields=image(self,'leaf')
    return access.derived.getEffectiveWeight(self,fields,items)
end
function leafMethods:getWeaponPartWeightModifier(part)
    local fields=image(self,'leaf')
    return access.derived.getWeaponPartWeightModifier(self,fields,items,part)
end
function leafMethods:getLowLightBonus()
    local fields=image(self,'leaf')
    return access.derived.getLowLightBonus(self,fields,items)
end
function leafMethods:getMaxDamage()
    local fields=image(self,'leaf')
    return access.derived.getMaxDamage(self,fields,items)
end
local simple_getMaxRange=leafMethods.getMaxRange
function leafMethods:getMaxRange(...)
    if select('#',...)==0 then return simple_getMaxRange(self) end
    assert(select('#',...)==1,'invalid item argument count')
    local value=(...)
    local fields=image(self,'leaf')
    return access.derived.getMaxRange(self,fields,items,value)
end
function partMethods:getMaxUses()
    local fields=image(self,'part')
    return access.derived.getMaxUses(self,fields,items)
end
local simple_getMinSightRange=leafMethods.getMinSightRange
function leafMethods:getMinSightRange(...)
    if select('#',...)==0 then return simple_getMinSightRange(self) end
    assert(select('#',...)==1,'invalid item argument count')
    local value=(...)
    local fields=image(self,'leaf')
    return access.derived.getMinSightRange(self,fields,items,value)
end
local simple_getRecoilDelay=leafMethods.getRecoilDelay
function leafMethods:getRecoilDelay(...)
    if select('#',...)==0 then return simple_getRecoilDelay(self) end
    assert(select('#',...)==1,'invalid item argument count')
    local value=(...)
    local fields=image(self,'leaf')
    return access.derived.getRecoilDelay(self,fields,items,value)
end
function leafMethods:getTreeDamage()
    local fields=image(self,'leaf')
    return access.derived.getTreeDamage(self,fields,items)
end
function leafMethods:getWeaponSprite()
    local fields=image(self,'leaf')
    return access.derived.getWeaponSprite(self,fields,items)
end
function leafMethods:isTorchCone()
    local fields=image(self,'leaf')
    return access.derived.isTorchCone(self,fields,items)
end
function leafMethods:setActivated(value)
    local fields=image(self,'leaf',true)
    assert(type(value)=='boolean','expected activation state')
    if fields.activeLight then image(fields.activeLight,'part',true) end
    return access.derived.setActivated(self,fields,items,value)
end
function partMethods:setCurrentUsesFloat(value)
    local fields=image(self,'part',true)
    assert(type(value)=='number','expected fractional uses')
    return access.derived.setCurrentUsesFloat(self,fields,items,value)
end
function partMethods:setUsedDelta(value)
    local fields=image(self,'part',true)
    assert(type(value)=='number','expected fractional uses')
    return access.derived.setUsedDelta(self,fields,items,value)
end
local function attachLeaf(item,kind)
    local fields=leafImages[item]
    if not fields then
        fields={canBeRemote=false,currentAmmoCount=0,maxAmmo=0,remoteControlId=-1,remoteController=false,remoteRange=0}
        leafImages[item]=fields
    end
    local methods=baseMethods
    if kind=='leaf' then
        methods=leafMethods
        fields.aimingPerkCritModifier=0
        fields.aimingPerkHitChanceModifier=float(0)
        fields.aimingPerkMinAngleModifier=float(0)
        fields.aimingPerkRangeModifier=float(0)
        fields.aimingTime=0
        fields.alwaysKnockdown=false
        fields.ammoPerShoot=1
        fields.angleFalloff=false
        fields.attachmentList=ArrayList.new()
        fields.baseSpeed=float(1.0)
        fields.bloodLevel=float(0)
        fields.canBarricade=false
        fields.canBePlaced=false
        fields.canBeReused=false
        fields.cantAttackWithLowestEndurance=false
        fields.clickSound="Stormy9mmClick"
        fields.clipSize=0
        fields.conditionLowerChance=10
        fields.containsClip=false
        fields.criticalChance=float(20.0)
        fields.criticalDamageMultiplier=float(2.0)
        fields.cyclicRateMultiplier=float(0)
        fields.damageMakeHole=false
        fields.doSwingBeforeImpact=float(0)
        fields.doorDamage=1
        fields.doorHitSound="BaseballBatHit"
        fields.enduranceMod=float(1.0)
        fields.explosionDuration=0
        fields.explosionPower=0
        fields.explosionRange=0
        fields.explosionTimer=0
        fields.extraDamage=float(0)
        fields.fireRange=0
        fields.fireStartingChance=0
        fields.fireStartingEnergy=0
        fields.haveChamber=true
        fields.hitChance=0
        fields.hitFloorSound="BatOnFloor"
        fields.hitSound="BaseballBatHit"
        fields.impactSound="BaseballBatHit"
        fields.insertAllBulletsReload=false
        fields.isAimedFirearm=false
        fields.isAimedHandWeapon=false
        fields.isExplosive=false
        fields.isJammed=false
        fields.isMelee=true
        fields.jamGunChance=float(5.0)
        fields.knockBackOnNoDeath=true
        fields.knockdownMod=float(1.0)
        fields.maxAngle=float(1.0)
        fields.maxDamage=float(1.5)
        fields.maxHitCount=1000
        fields.maxRange=float(1.0)
        fields.maxSightRange=float(6.0)
        fields.minAngle=float(0.5)
        fields.minDamage=float(0.4)
        fields.minRange=float(0)
        fields.minRangeRanged=float(0)
        fields.minSightRange=float(2.0)
        fields.minimumSwingTime=float(0.5)
        fields.multipleHitConditionAffected=true
        fields.noiseFactor=float(0)
        fields.noiseRange=0
        fields.otherBoost=float(1.0)
        fields.otherHandUse=false
        fields.piercingBullets=false
        fields.projectileCount=1
        fields.projectileSpread=float(0)
        fields.projectileWeightCenter=float(1.0)
        fields.pushBackMod=float(1.0)
        fields.rackAfterShoot=false
        fields.rangeFalloff=false
        fields.ranged=false
        fields.recoilDelay=0
        fields.reloadTime=0
        fields.roundChambered=false
        fields.runAnim="Run"
        fields.sensorRange=0
        fields.shareEndurance=true
        fields.smokeRange=0
        fields.soundGain=float(1.0)
        fields.soundRadius=0
        fields.soundVolume=0
        fields.spentRoundChambered=false
        fields.spentRoundCount=0
        fields.splatBloodOnNoDeath=false
        fields.splatNumber=2
        fields.splatSize=float(1.0)
        fields.subCategory=""
        fields.swingSound="BaseballBatSwing"
        fields.swingTime=float(1.0)
        fields.toHitModifier=float(1.0)
        fields.treeDamage=0
        fields.triggerExplosionTimer=0
        fields.useEndurance=true
        fields.useSelf=false
        fields.weaponLength=float(0)
    elseif kind=='part' then
        methods=partMethods
        fields.aimingTime=0
        fields.angle=float(0)
        fields.clipSize=0
        fields.damage=float(0)
        fields.hitChance=0
        fields.lowLightBonus=float(0)
        fields.maxRange=float(0)
        fields.maxSightRange=float(0)
        fields.minRangeRanged=float(0)
        fields.minSightRange=float(0)
        fields.mountOn=ArrayList.new()
        fields.recoilDelay=float(0)
        fields.reloadTime=0
        fields.spreadModifier=float(0)
        fields.useDelta=float(0.03125)
        fields.weightModifier=float(0)
    end
    fields.class=kind
    for name,method in pairs(methods) do item[name]=method end
    return item
end
function InventoryItemFactory.CreateItem(value,delta,base,tex)
    if type(tex)=='string' then
        assert(type(value)=='string' and type(delta)=='string' and type(base)=='string')
        local raw=api.itemSnapshot({[1]=allocate(),[3]=base,[5]=10,[6]=10,
            [7]=1,[8]=1,[9]=false,[10]=false,hidden=false,repairs=0,itemCount=1})
        -- Only the unregistered four-string constructor permits
        -- changing its name or definition. Preserve the private
        -- handle and never grant a signed creation receipt.
        local module,script,kind,registry=value,nil,nil,nil
        function raw:getModule() return module end
        function raw:setModule(name) assert(type(name)=='string') module=name end
        function raw:setType(name) assert(type(name)=='string') self[3]=name end
        function raw:getFullType() return module..'.'..self[3] end
        function raw:getOriginalName() return delta end
        function raw:getScriptItem() return script end
        function raw:setScriptItem(item) script=item end
        function raw:getRegistry_id() return registry end
        function raw:setRegistry_id(item)
            if item:getFullName()==self:getFullType() then registry=item:getRegistry_id() end
        end
        function raw:setItemType(token) kind=token end
        function raw:isItemType(token) return kind==token end
        previews[raw]=raw[1]
        attachLeaf(raw,'base')
        raw.getName=function(self) return self[19] or delta end
        raw:setTexture(texture(tex))
        raw:setWorldTexture(tex:gsub('Item_','media/inventory/world/WItem_')..'.png')
        return raw
    end
    if type(value)=='string' and type(delta)=='number' and type(base)=='string' then
        local script=manager:getItem(value)
        if not script then return nil end
        return materialize(script[1],delta,true,base)
    end
    if type(value)=='table' and value.getScriptItem then
        local item=create(delta,1,true)
        if not item then return nil end
        if not copyAppearance(value,item) then
            api.releasePreviewEntity(item)
            previews[item]=nil
            return nil
        end
        return item
    end
    if type(delta)=='table' and delta.food then
        local item=create(value,1,true)
        if not item or not item.food then return nil end
        for _,field in ipairs({'BaseHunger','HungChange',
            'Carbohydrates','Lipids','Proteins','Calories'}) do
            item['set'..field](item,delta['get'..field](delta))
        end
        for _,field in ipairs({'BoredomChange','UnhappyChange'}) do
            item['set'..field](item,delta['get'..field..'Unmodified'](delta))
        end
        return item
    end
    if type(delta)~='number' and delta~=nil then return nil end
    return create(value,delta,base)
end
function instanceItem(value,delta)
    if type(value)=='table' and value.getFullName then value=value:getFullName() end
    return create(value,delta,true)
end
-- Legacy KeyRing has a key list distinct from a signed inventory
-- container whose script happens to carry the key-ring tag.
-- Raw Java constructors select textures and identifiers only.
-- No signed factory draw, registry grant or world item is created.
do
    local raw=InventoryItemFactory.CreateItem
    function api.constructLeaf(module,name,kind,spec)
        if type(spec)=='string' then return raw(module,name,kind,spec) end
        assert(type(spec)=='table' and spec.getFullName
            and manager:FindItem(spec:getFullName(),false)==spec,'unknown script item')
        local key=icon(spec)
        local item=raw(module,name,kind,key or '')
        item:setTexture(spec:getNormalTexture())
        if not key then item:setWorldTexture(nil) end
        return item
    end
    InventoryItem=InventoryItem or {}
    HandWeapon={}
    function HandWeapon.new(module,name,kind,spec)
        local instance=api.constructLeaf(module,name,kind,spec)
        instance:setItemType(ItemType.WEAPON)
        return attachLeaf(instance,'leaf')
    end
    WeaponPart={}
    function WeaponPart.new(module,name,kind,tex)
        assert(type(tex)=='string','expected texture name')
        local instance=api.constructLeaf(module,name,kind,tex)
        -- The paired raw constructor uses the same item type as its parent view.
        instance:setItemType(ItemType.WEAPON)
        return attachLeaf(instance,'part')
    end
    InventoryItem.new=api.constructLeaf
    ComboItem={new=api.constructLeaf}
    Clothing=Clothing or {}
    function Clothing.new(module,name,kind,spec,palette,sprite)
        assert((palette==nil or type(palette)=='string') and (sprite==nil or type(sprite)=='string'))
        local item=api.constructLeaf(module,name,kind,spec)
        item.family='clothing'
        item:setItemType(ItemType.CLOTHING)
        item.palette,item.clothingSprite=palette,sprite
        item:setColor(Color.new(float(ZombRand(255)/255),float(ZombRand(255)/255),float(ZombRand(255)/255)))
        api.previewGarment(item,true)
        wearActions(item)
        return item
    end
    function Clothing.CreateFromSprite(sprite)
        if type(sprite)~='string' then return nil end
        local script=manager:FindItem(sprite,true)
        if not script or not (script:isItemType(ItemType.CLOTHING)
            or script:isItemType(ItemType.ALARM_CLOCK_CLOTHING)) then return nil end
        local item=create(script:getFullName(),1,true)
        if item and item:IsClothing() then return item end
    end
end
KeyRing={}
function KeyRing.new(module,name,key,tex)
    local ring=InventoryItemFactory.CreateItem(module,name,key,tex)
    local keys=ArrayList.new()
    ring:setItemType(ItemType.KEY_RING)
    function ring:addKey(value) keys:add(value) end
    function ring:getKeys() return keys end
    function ring:containsKeyId(id)
        for i=0,keys:size()-1 do
            if keys:get(i):getKeyId()==id then return true end
        end
        return false
    end
    function ring:getCategory() return self.mainCategory or 'Key Ring' end
    function ring:setKeys(source)
        -- The legacy setter clears the argument, including when
        -- the caller passed the ring's own list.
        source:clear()
        keys:addAll(source)
    end
    return ring
end
return previews
"#;

// Membership is private to this VM. A copied table, even one bearing a
// valid ID, cannot be transferred or remove an item from a delivered view.
const SCRATCH: &str = r#"
local api,previews,float=...
local c=api.containerMethods
local scratch=setmetatable({},{__mode='k'})
local spent=setmetatable({},{__mode='k'})
local pockets=setmetatable({},{__mode='kv'})
local manager=getScriptManager()
local oldLoad,oldMass=c.getCapacityWeight,c.getContentsWeight
function ItemContainer.new(id,kind,square,parent)
    if type(id)=='string' then id,kind,square,parent=-1,id,kind,square end
    local inv=api.newContainer()
    scratch[inv]=true
    inv.id,inv.kind,inv.square,inv.owner=id or -1,kind or 'none',square,parent
    inv.names={}
    if inv:isFridge() then inv.AgeFactor,inv.CookingFactor=float(0.02),0 end
    return inv
end
function c:setType(name) if scratch[self] then self.kind=name end end
function c:setParent(obj) if scratch[self] then self.owner=obj end end
function c:setSourceGrid(sq) if scratch[self] then self.square=sq end end
function c:setCapacity(n)
    if scratch[self] then
        assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647)
        self.capacity=n
    end
end
function c:setCustomName(name)
    if not scratch[self] then return end
    local key,value=self:getType()..'_customContainerName',name==nil and 'null' or tostring(name)
    if api.renameContainer and api.renameContainer(self,key,value) then return end
    self.names[key]=value
end
function c:getContentsWeight()
    if not scratch[self] then return oldMass(self) end
    local mass=0
    for _,v in ipairs(self.items) do mass=float(mass+v:getUnequippedWeight()) end
    return mass
end
function c:getCapacityWeight()
    if scratch[self] then return self:getContentsWeight() end
    return oldLoad(self)
end
local function contents(v)
    local weight=pockets[v]:getContentsWeight()
    if v.fluid then weight=float(weight+v.fluid:getAmount()) end
    return weight
end
local function equipped(v)
    local factor=float(1-float(v:getWeightReduction()/100))
    return float(float(v:getActualWeight()*float(0.3))+float(contents(v)*factor))
end
local function pocketLimit(v,capacity)
    local limit=float(50-v:getActualWeight())
    if capacity>limit then return (math.modf(limit)) end
    return capacity
end
local function pocketCapacity(v)
    return pocketLimit(v,pockets[v]:getCapacity())
end
local function pocketEffective(v,actor)
    return pocketLimit(v,pockets[v]:getEffectiveCapacity(actor))
end
function api.previewFoodMove(v)
    if api.editablePreview(v) then v:updateAge() end
end
local function visit(v,method,inv)
    if not api.editablePreview(v) then return end
    local child=pockets[v]
    for _,entry in ipairs(child.items) do
        if entry[12]==child and entry[method] then entry[method](entry,inv) end
    end
end
local function age(v) visit(v,'updateAge') end
local function before(v,inv) visit(v,'OnBeforeRemoveFromContainer',inv) end
local function setLocation(v,location)
    if location~=nil then assert(ItemBodyLocation.get(location),'unregistered body location') end
    v.equipLocation=location and tostring(location)
end
local function setPocket(v,inv)
    if inv==pockets[v] then return end
    if not api.editablePreview(v) or v[12] or v:getWorldItem() or #pockets[v].items>0
        or not scratch[inv] or inv.parent or inv.owner or inv.square or #inv.items>0 then return end
    pockets[v].parent=nil
    inv.parent,inv.capacity,inv.weightReduction=v,v[14],v[15]
    pockets[v],v[18]=inv,inv
end
function api.previewBag(v)
    local child=ItemContainer.new(-1,v:getType())
    child.parent,child.capacity,child.weightReduction=v,v[14],v[15]
    child.explored,child.looted=v.explored,v.looted
    api.bindBagPolicy(child,v)
    pockets[v],v[18]=child,child
    v.getContentsWeight,v.getEquippedWeight=contents,equipped
    v.getCapacity,v.getEffectiveCapacity=pocketCapacity,pocketEffective
    v.updateAge,v.OnBeforeRemoveFromContainer=age,before
    v.setCanBeEquipped,v.setItemContainer=setLocation,setPocket
    local original=v.setWeightReduction
    v.setWeightReduction=function(self,value)
        original(self,value)
        pockets[self]:setWeightReduction(self[15])
    end
end
InventoryContainer={}
function InventoryContainer.new(module,name,kind,texture)
    assert(type(texture)=='string','expected a texture name')
    local v=api.constructLeaf(module,name,kind,texture)
    v:setItemType(ItemType.CONTAINER)
    v.family,v[14],v[15],v[16],v[17]='container',50,0,0,0
    v.explored,v.looted=false,false
    api.bagDetails(v,nil,false,0,0)
    api.previewBag(v)
    v[18].id=0
    return v
end
local function detached(v)
    local handle=previews[v]
    return handle and handle==v[1] and handle<0 and not spent[v] and v[18]==pockets[v]
        and (v[12]==nil or scratch[v[12]] and v[12].byID[handle]==v)
end
local function empty(v)
    return not pockets[v] or #pockets[v].items==0
end
local function rebase(inv,root,depth)
    assert(depth<=16,'invalid preview nesting')
    inv.root=root
    for _,child in ipairs(inv.children) do rebase(child,root,depth+1) end
end
local function fits(inv,v)
    if not scratch[inv] or not detached(v) or v.getWorldItem and v:getWorldItem() then return false end
    if api.nestEgg and api.nestEgg(v) then return false end
    if api.inResource and api.inResource(v) then return false end
    if api.isTrough and api.isTrough(inv.owner) and (inv.owner:getContainer()~=inv
        or not inv.owner:isItemAllowedInContainer(inv,v) or inv.owner:getWater()>0) then return false end
    if ItemContainer.chainContainsContainingItem(inv,v[1]) then return false end
    if not pockets[v] then return true end
    -- Compare references too: the first preview shares the default
    -- container sentinel (-1), which chainContains... must ignore.
    local depth,cursor=1,inv
    while cursor and cursor.parent do
        if cursor.parent==v or depth>=16 then return false end
        cursor,depth=cursor.parent[12],depth+1
    end
    local function bounded(child,n)
        if not scratch[child] or n>16 or child==inv then return false end
        for _,inner in ipairs(child.children) do
            if not bounded(inner,n+1) then return false end
        end
        return true
    end
    return bounded(pockets[v],depth)
end
local function detach(inv,i)
    local current=inv.items[i]
    if current.OnBeforeRemoveFromContainer then current:OnBeforeRemoveFromContainer(inv) end
    if current.stopEquippedAndActivatedSound then current:stopEquippedAndActivatedSound() end
    if api.onPreviewUnequip then api.onPreviewUnequip(inv,inv.items[i]) end
    local v=table.remove(inv.items,i)
    inv.byID[previews[v]],v[12]=nil,nil
    inv.dirty,inv.drawDirty=true,true
    local child=pockets[v]
    if child then
        for j,entry in ipairs(inv.children) do
            if entry==child then table.remove(inv.children,j); break end
        end
        rebase(child,child,1)
    end
    if api.isTrough and api.isTrough(inv.owner) then inv.owner:onRemoveFood() end
    return v
end
local function remove(inv,v)
    if not scratch[inv] or not detached(v) or v[12]~=inv then return false end
    for i,entry in ipairs(inv.items) do
        if entry==v then detach(inv,i); return true end
    end
    return false
end
local function attach(inv,v,mode)
    if not fits(inv,v) then return nil end
    if inv.byID[v[1]] then return inv.byID[v[1]] end
    if v[12] and not remove(v[12],v) then return nil end
    inv.items[#inv.items+1]=v
    inv.byID[v[1]],v[12],inv.drawDirty=v,inv,true
    local child=pockets[v]
    if child then
        inv.children[#inv.children+1]=child
        rebase(child,inv.root,1)
    end
    if inv.owner then
        inv.dirty=true
        if inv.owner.DirtySlice and not inv.owner.getInventory then inv.owner:DirtySlice() end
    end
    if mode~='blind' and mode~='fraction' then api.cell:addToProcessItems(v) end
    if not mode and v.OnAddedToContainer then v:OnAddedToContainer(inv) end
    if api.isTrough and api.isTrough(inv.owner) then inv.owner:onFoodAdded() end
    return v
end
function api.itemMethods:setContainer(container)
    if not detached(self) or self[12]==container then return end
    if container==nil then
        if self[12] then remove(self[12],self) end
    elseif scratch[container] and not container.byID[self[1]] then
        attach(container,self)
    end
end
function InventoryItem.RemoveFromContainer(item)
    if not detached(item) then return false end
    local inv=item:getContainer()
    if inv then return remove(inv,item) end
    -- Detached floor items are held by the square's world-object lists.
    local world=item:getWorldItem()
    if not world or not api.isDropSquare(world:getSquare()) then return false end
    world:removeFromSquare()
    if item:getWorldItem() then return false end
    world:removeFromWorld()
    return true
end
function c:dumpContentsInSquare(square)
    if not scratch[self] or not api.isDropSquare(square) then return end
    local pending={}
    for i,v in ipairs(self.items) do
        if not detached(v) or v[12]~=self or v:getWorldItem() or api.inResource(v) then return end
        pending[i]=v
    end
    -- Placement may unlink the item. Never walk a shrinking list by index
    -- or discard an item for which the square declined placement.
    for _,v in ipairs(pending) do
        if v[12]==self then square:AddWorldInventoryItem(v,0,0,0) end
    end
end
function c:takeItemsFrom(other)
    if self==other or not scratch[self] or not scratch[other] then return false end
    local pending={}
    for i,v in ipairs(other.items) do
        if not fits(self,v) or v[12]~=other or self.byID[v[1]] then return false end
        pending[i]=v
    end
    for _,v in ipairs(pending) do assert(attach(self,v)==v) end
    return true
end
-- Stage every reference before releasing a single item. Kept tools
-- remain available. A spent preview cannot be reused in another craft.
api.previewSpent=function(v) return spent[v]==true end
api.editablePreview=function(v) return detached(v)==true end
api.isScratchContainer=function(inv) return scratch[inv]==true end
-- Reset releases component state, not item ownership. Inspect all nested
-- pockets before releasing the first object. Ownership and resource locks
-- are private VM records, never inferred from a script-supplied item ID.
local function idle(v)
    return detached(v) and not v:getWorldItem() and not v:isEquipped()
        and not (api.previewEquipped and api.previewEquipped(v))
        and not (api.inResource and api.inResource(v))
end
local function freeRoot(inv)
    for depth=0,16 do
        if not inv then return true end
        if not scratch[inv] then return false end
        local bag=inv.parent
        if not bag then return true end
        if not idle(bag) or pockets[bag]~=inv then return false end
        inv=bag[12]
    end
    return false
end
-- A load replaces membership without firing gameplay callbacks. Check
-- the full old and incoming trees before the first ownership change.
function api.bagPocket(item)
    local pocket=pockets[item]
    assert(pocket and item[18]==pocket and pocket.parent==item
        and scratch[pocket] and detached(item),'invalid detached bag')
    return pocket
end
function api.containerMembers(inv)
    assert(scratch[inv] and #inv.items<=4096,'invalid detached container')
    local list=ArrayList.new()
    local seen={}
    for _,child in ipairs(inv.items) do
        local handle=previews[child]
        assert(detached(child) and child[12]==inv and inv.byID[handle]==child and not seen[child],
            'invalid detached inventory membership')
        seen[child]=true
        list:add(child)
    end
    return list
end
-- Append only newly decoded items. Validate the complete receiving tree
-- before changing membership and keep every retained item and bag handle.
function api.stageContainerAppend(inv,items,replaced)
    assert(freeRoot(inv) and scratch[inv] and items:size()<=4096,'invalid receiving inventory')
    local seen,ids,added,count={},{},{},0
    local function inspect(v,parent,depth,incoming)
        local id=api.savedPreviewId(v)
        count=count+1
        assert(count<=4096 and depth<=16 and detached(v) and v[12]==parent and not seen[v] and not ids[id],
            'invalid or duplicate inventory member')
        if incoming then assert(idle(v) and api.mayResetPreview(v),'busy incoming item') end
        seen[v],ids[id]=true,v
        if pockets[v] then
            local child=api.bagPocket(v)
            for _,inside in ipairs(child.items) do inspect(inside,child,depth+1,incoming) end
        end
    end
    local root=inv.root
    assert(scratch[root],'invalid inventory root')
    for _,member in ipairs(root.items) do inspect(member,root,1,false) end
    if replaced then
        assert(items:size()==1 and seen[replaced] and replaced[12]==inv
            and not api.inResource(replaced) and empty(replaced),'invalid replacement target')
        ids[api.savedPreviewId(replaced)]=nil
    end
    for i=0,items:size()-1 do
        local v=items:get(i)
        local existing=ids[api.savedPreviewId(v)]
        if existing then
            assert(not replaced and existing[12]==inv and existing:getFullType()==v:getFullType(),
                'conflicting item identity')
        else
            inspect(v,nil,1,true)
            assert(fits(inv,v),'ineligible inventory insertion')
            added[#added+1]=v
        end
    end
    return function()
        if replaced then assert(remove(inv,replaced),'stale replacement target') end
        for _,v in ipairs(added) do
            inv.items[#inv.items+1]=v
            inv.byID[previews[v]],v[12]=v,inv
            if pockets[v] then
                inv.children[#inv.children+1]=pockets[v]
                rebase(pockets[v],root,1)
            end
        end
        if #added>0 then
            inv.dirty,inv.drawDirty,inv.explored=true,true,true
            for _,v in ipairs(added) do
                api.itemUpdateCell(v):addToProcessItems(v)
                if v.OnAddedToContainer then v:OnAddedToContainer(inv) end
            end
            if api.isTrough and api.isTrough(inv.owner) then inv.owner:onFoodAdded() end
        end
        return added
    end
end
-- Private inventory inspection permits a direct removal or a transfer
-- of one leaf. Check both trees before detaching equipped gear. Normal
-- removal clears both hand references, worn slots and attached items.
function api.stageInspectorMove(owner,inv,old,receiver,into,value)
    if not api.canReplaceAppearance(owner) or not freeRoot(inv)
        or inv.root~=owner:getInventory() or not detached(old) or old[12]~=inv
        or old.usingPlayer or old.animal or not empty(old) or not api.mayResetPreview(old)
        or api.inResource(old) or api.nestEgg and api.nestEgg(old) then return end
    if not receiver then return function() return remove(inv,old) end end
    if not api.canReplaceAppearance(receiver) or receiver==owner or owner:getCell()~=receiver:getCell()
        or receiver:getInventory()~=into or not freeRoot(into) or into.root~=into
        or not fits(into,value) or into.byID[value[1]] or not empty(value)
        or value~=old and (not idle(value) or value[12]~=nil) then return end
    local ids,visited,count={},{},0
    local function checkTree(parent,depth)
        if depth>16 or visited[parent] then return false end
        visited[parent]=true
        local list=api.containerMembers(parent)
        count=count+list:size()
        if count>=4096 then return false end
        for i=0,list:size()-1 do
            local item=list:get(i)
            local id=api.savedPreviewId(item)
            if ids[id] or id==api.savedPreviewId(value) then return false end
            ids[id]=true
            if pockets[item] and not checkTree(api.bagPocket(item),depth+1) then return false end
        end
        return true
    end
    if not checkTree(into,1) then return end
    return function()
        if not remove(inv,old) then return false end
        assert(attach(into,value,'blind')==value,'detached transfer changed')
        api.itemUpdateCell(value):addToProcessItems(value)
        if value.OnAddedToContainer then value:OnAddedToContainer(into) end
        return true
    end
end
-- A preview trade moves existing direct members between two
-- authenticated player roots. Offers never contain bag subtrees.
local function canOffer(actor,inv,item)
    return api.isPreviewPlayer(actor) and actor:getInventory()==inv
        and scratch[inv] and inv.root==inv and inv:getParent()==actor and freeRoot(inv)
        and idle(item) and item[12]==inv and not pockets[item]
        and not item.usingPlayer and api.mayResetPreview(item)
        and not (api.nestEgg and api.nestEgg(item))
        and (not item.OnBeforeRemoveFromContainer or item.OnBeforeRemoveFromContainer==api.previewFoodMove)
end
function api.previewOffer(actor,inv,item)
    if not api.canReplaceAppearance(actor) or not canOffer(actor,inv,item) then return end
    return {item=item,id=previews[item],saved=api.savedPreviewId(item)}
end
function api.transferPreviewOffers(actors,invs,offers)
    if actors[1]==actors[2] or invs[1]==invs[2] or actors[1]:getCell()~=actors[2]:getCell() then return false end
    local staged,weight,seen,ids,count={{},{}},{},{},{},0
    local function inspect(inv,depth)
        if depth>16 then return false end
        for _,v in ipairs(inv.items) do
            count=count+1
            if count>8192 or seen[v] or not detached(v) or v[12]~=inv then return false end
            local id=api.savedPreviewId(v)
            if ids[id] then return false end
            seen[v],ids[id]=true,true
            local pocket=pockets[v]
            if pocket and (not scratch[pocket] or pocket.root~=inv.root or pocket.parent~=v
                or not inspect(pocket,depth+1)) then return false end
        end
        return true
    end
    for i=1,2 do
        local actor,inv=actors[i],invs[i]
        if not api.canReplaceAppearance(actor) or actor:getInventory()~=inv or actor:isDead()
            or not inspect(inv,1) or #offers[i]>20 then return false end
        weight[i]=inv:getCapacityWeight()
    end
    local leaving={}
    for i=1,2 do
        local into=invs[3-i]
        for _,entry in ipairs(offers[i]) do
            local item=entry.item
            if not seen[item] or leaving[item] or not canOffer(actors[i],invs[i],item)
                or previews[item]~=entry.id or api.savedPreviewId(item)~=entry.saved
                or into.byID[entry.id] or not fits(into,item) or not into:isItemAllowed(item) then return false end
            local mass=item:getUnequippedWeight()
            if not (mass>=0 and mass<math.huge) then return false end
            weight[i],weight[3-i]=weight[i]-mass,weight[3-i]+mass
            leaving[item]=true
        end
    end
    for i=1,2 do
        local inv,nextItems=invs[i],staged[i]
        if not (ItemContainer.floatingPointCorrection(weight[i])<=inv:getEffectiveCapacity(actors[i])) then return false end
        for _,item in ipairs(inv.items) do
            if not leaving[item] then nextItems[#nextItems+1]=item end
        end
        for _,entry in ipairs(offers[3-i]) do nextItems[#nextItems+1]=entry.item end
        if #nextItems>4096 then return false end
    end
    -- No container callbacks between removing the first index and
    -- publishing both complete lists. Unmoved pockets retain their roots.
    for i=1,2 do
        local inv=invs[i]
        for _,entry in ipairs(offers[i]) do inv.byID[entry.id]=nil end
        for k=#inv.items,1,-1 do inv.items[k]=nil end
        for k,v in ipairs(staged[i]) do inv.items[k]=v end
        for _,entry in ipairs(offers[3-i]) do
            inv.byID[entry.id],entry.item[12]=entry.item,inv
        end
        inv.dirty,inv.drawDirty,inv.explored=true,true,true
    end
    for i=1,2 do
        for _,entry in ipairs(offers[3-i]) do
            local item=entry.item
            api.itemUpdateCell(item):addToProcessItems(item)
            if item.OnAddedToContainer then item:OnAddedToContainer(invs[i]) end
        end
    end
    return true
end
function api.stageContainer(inv,known,all,info)
    assert(scratch[inv] and freeRoot(inv) and known:size()==all:size(),'unavailable container data')
    local seen,old,incoming={},{},{}
    local count=0
    local function check(child,parent,depth)
        count=count+1
        assert(depth<=16 and count<=8192 and idle(child) and child[12]==parent
            and not seen[child] and api.mayResetPreview(child),'busy inventory member')
        seen[child]=true
        if pockets[child] then
            local p=api.bagPocket(child)
            for _,entry in ipairs(p.items) do check(entry,p,depth+1) end
        end
    end
    for i,child in ipairs(inv.items) do
        check(child,inv,1)
        old[i]=child
    end
    for i=0,known:size()-1 do
        local child=known:get(i)
        check(child,nil,1)
        assert(fits(inv,child),'container depth limit')
        incoming[i+1]=child
    end
    return function()
        -- Keep the original item array for already-retained list views.
        for i,child in ipairs(old) do
            inv.items[i],inv.byID[previews[child]],child[12]=nil,nil,nil
            local pocket=pockets[child]
            if pocket then rebase(pocket,pocket,1) end
        end
        for i=#inv.children,1,-1 do inv.children[i]=nil end
        for i,child in ipairs(incoming) do
            inv.items[i],inv.byID[previews[child]],child[12]=child,child,inv
            local pocket=pockets[child]
            if pocket then
                inv.children[#inv.children+1]=pocket
                rebase(pocket,inv.root,1)
            end
        end
        inv.kind,inv.explored,inv.looted=info.kind,info.explored,info.looted
        inv.includingObsoleteItems,inv.capacity,inv.dirty=all,info.capacity,false
        if inv.parent then
            inv.parent.explored,inv.parent.looted=info.explored,info.looted
            if info.id then
                inv.id,inv.weightReduction=info.id,info.reduction
                inv.parent[15]=info.reduction
            end
        end
    end
end
local function resetItems(inv,one)
    if not freeRoot(inv) then return end
    local staged,seen={},{}
    local function stage(v,parent,depth)
        if depth>16 or seen[v] or not idle(v) or v[12]~=parent or #staged>=4096 then return false end
        if not api.mayResetPreview(v) then return false end
        seen[v]=true
        staged[#staged+1]=v
        local pocket=pockets[v]
        if pocket then
            if not scratch[pocket] or pocket.parent~=v then return false end
            for _,child in ipairs(pocket.items) do
                if not stage(child,pocket,depth+1) then return false end
            end
        end
        return true
    end
    if one then
        if not stage(one,inv,0) then return end
    else
        for _,child in ipairs(inv.items) do
            if not stage(child,inv,0) then return end
        end
    end
    for _,v in ipairs(staged) do api.resetPreview(v) end
end
function c:reset()
    if scratch[self] then resetItems(self) end
end
function api.itemMethods:reset()
    if detached(self) then resetItems(self[12],self) end
end
function api.itemMethods:getStringItemType()
    local fullType=self:getFullType()
    local script=fullType and manager:FindItem(fullType)
    if not script or script:isItemType(nil) then return 'Other' end
    if script:isItemType(ItemType.FOOD) then
        return script:initialCannedFood() and 'CannedFood' or 'Food'
    end
    if script:isItemType(ItemType.LITERATURE) then return 'Literature' end
    if script:initialMedical() then return 'Medical' end
    if script:initialSurvivalGear() then return 'SurvivalGear' end
    if script:initialMechanicsItem() then return 'Mechanic' end
    return 'Other'
end
api.consumePreview=function(v,inv)
    if api.nestEgg and api.nestEgg(v) then return false end
    if api.inResource and api.inResource(v) then return false end
    if not detached(v) or not empty(v) or v[12]~=inv then return false end
    if inv and not remove(inv,v) then return false end
    api.cell:addToProcessItemsRemove(v)
    api.releasePreviewEntity(v)
    if pockets[v] then scratch[pockets[v]]=nil end
    spent[v]=true
    return true
end
api.replacePreviewIdentity=function(old,nextItem)
    if api.nestEgg and (api.nestEgg(old) or api.nestEgg(nextItem)) then return false end
    if old==nextItem or not detached(old) or not detached(nextItem)
        or old[12] or nextItem[12] or pockets[old] or pockets[nextItem] then return false end
    local handle=previews[old]
    api.releasePreviewEntity(old)
    api.releasePreviewEntity(nextItem)
    spent[old]=true
    previews[nextItem],nextItem[1]=handle,handle
    return true
end
-- OnCreate runs after release. Retain a detached copy of the
-- consumed device only until its first accessory recovery.
local salvage=setmetatable({},{__mode='k'})
function api.takePreviewRadioParts(v)
    local device=salvage[v]
    salvage[v]=nil
    return device
end
api.consumePreviews=function(rows,custody,checkOnly)
    local consume,seen={},{}
    for i=0,rows:size()-1 do
        local row=rows:get(i)
        for j=0,row:getAppliedItemsCount()-1 do
            local v=row:getAppliedItem(j)
            if api.nestEgg and api.nestEgg(v) then return false end
            if seen[v] or not detached(v) or pockets[v] then return false end
            if custody then
                if not api.hasResourceCustody(custody[v],v) then return false end
            elseif api.inResource and api.inResource(v) or v:getWorldItem() or v:isEquipped()
                or api.previewEquipped and api.previewEquipped(v) then return false end
            seen[v]=true
            if v[12] and not v[12]:getItems():contains(v) then return false end
            if not row.line:isKeep() then consume[#consume+1]=v end
        end
    end
    if checkOnly then return true end
    for _,v in ipairs(consume) do
        if custody then assert(custody[v]:removeItem(v)==v) end
        if v[12] then assert(remove(v[12],v)) end
        local device=v.family=='radio' and v:getDeviceData()
        if device and device:getParent()==v then salvage[v]=device:getClone() end
        api.cell:addToProcessItemsRemove(v)
        api.releasePreviewEntity(v)
        spent[v]=true
    end
    return true
end
function c:AddItem(value,delta,synch)
    if not scratch[self] then
        if delta~=nil then return false end
        return nil
    end
    if type(value)=='table' and value.itemType then value=value:toString() end
    if type(value)~='string' then return attach(self,value) end
    self.drawDirty=true
    -- The three-argument overload publishes a spawn image even
    -- when the flag is false, provided the item was created.
    if delta~=nil then
        if synch~=nil then assert(type(synch)=='boolean') end
        local v=InventoryItemFactory.CreateItem(value,delta)
        if not v or not attach(self,v,'fraction') then return false end
        if synch~=nil then v:SynchSpawn() end
        return true
    end
    local script=manager:FindItem(value)
    if not script or script:getObsolete() then return nil end
    local v=InventoryItemFactory.CreateItem(value)
    if v and v.food then v:setHeat(self:getTemperature()) end
    if v and v.fluid and script:isIsCookable() then v:setItemHeat(self:getTemperature()) end
    return attach(self,v,'name')
end
function c:SpawnItem(value,delta)
    if not scratch[self] then return end
    if type(value)=='string' then
        if delta~=nil then return self:AddItem(value,delta,true) end
        local v=self:AddItem(value)
        if v then v:SynchSpawn() end
        return v
    end
    -- The instance overload only announces existing ownership.
    if detached(value) then value:SynchSpawn() end
end
c.addItem,c.DoAddItem,c.DoAddItemBlind=c.AddItem,c.AddItem,c.AddItem
-- ItemUser has no direct Lua registration. All entry points pass
-- through the same private negative-handle ownership check.
local items=api.itemMethods
local function dropOf(v)
    local world=v.getWorldItem and v:getWorldItem()
    if world and world:getObjectIndex()~=-1 and world:getSquare() then return world end
end
local function actorOf(inv)
    local owner=inv and inv:getParent()
    if owner and owner.getInventory and owner:getInventory()==inv then return owner end
end
local function removeItem(v,replacement,silent)
    if not detached(v) or not empty(v) then return false end
    local world,inv=dropOf(v),v:getContainer()
    if world then
        world:removeFromWorld()
        world:removeFromSquare()
        if v:getWorldItem() then return false end
    elseif not inv then return false end
    local owner=actorOf(inv)
    if owner then
        if replacement and owner.getPrimaryHandItem and owner.setPrimaryHandItem
            and owner:getPrimaryHandItem()==v then owner:setPrimaryHandItem(replacement) end
        if replacement and owner.getSecondaryHandItem and owner.setSecondaryHandItem
            and owner:getSecondaryHandItem()==v then owner:setSecondaryHandItem(replacement) end
        if owner.removeFromHands then owner:removeFromHands(v) end
        if owner.getClothingItem_Back and owner.setClothingItem_Back
            and owner:getClothingItem_Back()==v then owner:setClothingItem_Back(nil) end
        if owner.removeWornItem and v.isWorn and v:isWorn() then owner:removeWornItem(v) end
    end
    local notify=not silent and api.prepareInventoryChange and api.prepareInventoryChange(inv,v)
    local consumed=api.consumePreview(v,inv)
    if consumed and notify then notify() end
    return consumed
end
local function addItem(v,output)
    if not detached(v) or not detached(output) or v==output
        or output:getContainer() or dropOf(output) then return end
    local world=dropOf(v)
    if world then
        local sq=world:getSquare()
        if sq.AddWorldInventoryItem then return sq:AddWorldInventoryItem(output,0,0,0,true) end
    else
        local inv=v:getContainer()
        if inv then return inv:AddItem(output) end
    end
end
local function createItems(v,name)
    if not name or name=='' then return end
    if not name:find('.',1,true) then name=v:getModule()..'.'..name end
    local script=manager:FindItem(name)
    if not script then return end
    local count=script:getCount()
    assert(count>=0 and count%1==0 and count<=128,'invalid replacement count')
    local pending={}
    for i=1,count do
        local out=InventoryItemFactory.CreateItem(name)
        if not out then break end
        pending[i]=out
    end
    for _,out in ipairs(pending) do
        if addItem(v,out) then out:copyConditionStatesFrom(v) end
    end
end
local oldDisappear,oldKeep=items.isDisappearOnUse,items.isKeepOnDeplete
function items:isDisappearOnUse()
    local value=oldDisappear(self)
    if value~=nil then return value end
    local script=self:getScriptItem()
    return not script or script:isDisappearOnUse()
end
function items:isKeepOnDeplete()
    local value=oldKeep(self)
    if value~=nil then return value end
    return not self:isDisappearOnUse()
end
function api.usePreviewItem(v,crafting,internal,amount,keep,destroy)
    if not detached(v) or not (v:isDisappearOnUse() or crafting or destroy) then return 0 end
    amount=amount or 1
    assert(amount>=0 and amount%1==0 and amount<=2147483647)
    local consumed=math.min(math.max(0,v:getCurrentUses()),amount)
    if not keep then v:setCurrentUses(v:getCurrentUses()-consumed) end
    if not internal and not crafting and not destroy then createItems(v,v:getReplaceOnUse()) end
    if v.drain and v:getCurrentUses()<=0 then createItems(v,v:getReplaceOnDeplete()) end
    if destroy or v:getCurrentUses()<=0 and not v:isKeepOnDeplete() then removeItem(v) end
    return consumed
end
api.removePreviewItem=removeItem
function items:Remove() removeItem(self) end
function items:Use(crafting,internal,sync)
    if not detached(self) or not empty(self) or not (self:isDisappearOnUse() or crafting) then return end
    self:setCurrentUses(self:getCurrentUses()-1)
    local inv=self:getContainer()
    if not inv then return end
    if not internal and not crafting and self:getReplaceOnUse() then
        local output=inv:AddItem(self:getReplaceOnUseFullType())
        if output then
            local r,g,b=self:getColorRed(),self:getColorGreen(),self:getColorBlue()
            output:setColorRed(r)
            output:setColorGreen(g)
            output:setColorBlue(b)
            output:setColor(Color.new(r,g,b))
            output:setCustomColor(true)
            if output.setModelIndex then output:setModelIndex(self:getModelIndex()) end
            output:copyConditionStatesFrom(self)
            output:setFavorite(self:isFavorite())
            inv.dirty,inv.drawDirty=true,true
        end
    end
    if self:getCurrentUses()<=0 and not self:isKeepOnDeplete() then removeItem(self)
    else self:checkSyncItemFields(sync) end
end
function items:UseItem() self:Use(false) end
function items:UseAndSync() self:Use(false,false,true) end
function items:setActivatedRemote(active)
    assert(type(active)=='boolean')
    self[10]=active
end
function items:setActivated(active)
    self:setActivatedRemote(active)
    if not active then self:stopEquippedAndActivatedSound() end
    local owner=actorOf(self:getContainer())
    if owner and self:canEmitLight() and owner.onWornItemsChanged then owner:onWornItemsChanged() end
end
-- Dedicated servers never enqueue items in a client mixer. A direct
-- request can only target the private character emitter of a scratch owner.
do
    local voices=setmetatable({},{__mode='k'})
    function items:stopEquippedAndActivatedSound()
        local state=voices[self]
        if not state then return end
        if state.id~=0 or state.emitter:isPlaying(state.name) then
            state.emitter:stopOrTriggerSound(state.id)
        end
        voices[self]=nil
    end
    function items:updateEquippedAndActivatedSound(emitter)
        if not detached(self) then return end
        local script=self:getScriptItem()
        local name=script and script:getSoundByID('EquippedAndActivated')
        if not name then return end
        if not emitter and self:isActivated() and self:IsDrainable() and self:getCurrentUses()<=0 then
            self:setActivated(false)
        end
        local player=actorOf(self:getContainer())
        if not api.isPreviewActor(player) or not self:isActivated() or not player:isEquipped(self) then
            self:stopEquippedAndActivatedSound()
            return
        end
        if not emitter then return end
        local current=player:getEmitter()
        local old=voices[self]
        if old and old.emitter==current and current:isPlaying(old.id) then return end
        self:stopEquippedAndActivatedSound()
        voices[self]={emitter=current,id=current:playSoundImpl(name,player),name=name}
    end
    function items:updateSound(emitter,...)
        if select('#',...)==0 then self:updateEquippedAndActivatedSound(emitter) end
    end
    function api.characterAudio:updateEquippedItemSounds()
        if not api.isPreviewActor(self) then return end
        local left,right=self:getPrimaryHandItem(),self:getSecondaryHandItem()
        if left then left:updateEquippedAndActivatedSound() end
        if right then right:updateEquippedAndActivatedSound() end
        local worn=self.getWornItems and self:getWornItems()
        if worn then
            for i=0,worn:size()-1 do worn:getItemByIndex(i):updateEquippedAndActivatedSound() end
        end
    end
end
function c:AddItemBlind(v)
    if not scratch[self] or not detached(v) then return nil end
    local weight=v.getWeight and v:getWeight() or v:getActualWeight()
    if float(self:getCapacityWeight()+weight)>self:getCapacity() then return nil end
    return attach(self,v,'blind')
end
local function snapshot(list)
    local entries={}
    for i=0,list:size()-1 do entries[i+1]=list:get(i) end
    return entries
end
function c:AddItems(value,n)
    if n==nil then
        if scratch[self] then
            for _,v in ipairs(snapshot(value)) do attach(self,v) end
        end
        return value
    end
    local result=ArrayList.new()
    if not scratch[self] then return result end
    if type(value)=='table' and value.getFullType then value=value:getFullType() end
    for i=1,n do
        local v=self:AddItem(value)
        if v then result:add(v) end
    end
    return result
end
c.addItems=c.AddItems
function c:removeAllItems()
    if not scratch[self] then return end
    for i=#self.items,1,-1 do detach(self,i) end
    self.drawDirty=true
end
function c:clear()
    if scratch[self] then self:removeAllItems(); self.dirty=true end
end
c.emptyIt=c.clear
function c:setItems(list)
    if not scratch[self] then return end
    local entries,seen=snapshot(list),{}
    for _,v in ipairs(entries) do
        if not fits(self,v) or seen[v] then return end
        seen[v]=true
    end
    self:clear()
    for _,v in ipairs(entries) do attach(self,v) end
end
function c:removeItemWithID(id)
    return remove(self,self.byID[id])
end
local function removeBelow(inv,id,depth,seen)
    if not scratch[inv] or seen[inv] then return false end
    seen[inv]=true
    for _,v in ipairs(inv.items) do
        if v:getID()==id then return remove(inv,v) end
        if depth<16 and pockets[v] and removeBelow(pockets[v],id,depth+1,seen) then return true end
    end
    return false
end
function c:removeItemWithIDRecurse(id)
    return removeBelow(self,id,0,{})
end
function c:DoRemoveItem(v) remove(self,v) end
local function consume(inv,i,v)
    if v:getCurrentUses()>1 then
        if v.setCurrentUses then v:setCurrentUses(v:getCurrentUses()-1) else v[7]=v[7]-1 end
        inv.dirty,inv.drawDirty=true,true
        return v
    end
    return detach(inv,i)
end
function c:Remove(value)
    if not scratch[self] or value==nil then return nil end
    if previews[value] then remove(self,value); return end
    for i,v in ipairs(self.items) do
        if type(value)=='string' then
            if v:getType()==value then consume(self,i,v); return end
        elseif v:isItemType(value) then return detach(self,i) end
    end
end
function c:RemoveOneOf(name,inside)
    if not scratch[self] then return nil end
    self.drawDirty=true
    for i,v in ipairs(self.items) do
        if v:getType()==name or v:getFullType()==name then return consume(self,i,v) end
    end
    if inside~=false then
        for _,bag in ipairs(self.items) do
            if bag[18] and bag[18]:RemoveOneOf(name,true) then return bag end
        end
    end
end
function c:RemoveAll(name,limit)
    local result=ArrayList.new()
    if not scratch[self] then return result end
    self.drawDirty=true
    local index=1
    while index<=#self.items do
        local v=self.items[index]
        if v:getType()==name or v:getFullType()==name then
            result:add(detach(self,index))
            if limit and result:size()>=limit then break end
        else index=index+1 end
    end
    return result
end
"#;
