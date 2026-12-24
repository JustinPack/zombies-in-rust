//! Single-model cosmetic glasses, jewelry and wristwatches from signed declarations.
//! Keep protection, visual aids, overlays and random texture sets outside
//! this factory. The stock cosmetic condition randomizer is a no-op.
use super::*;

#[derive(Clone, Default)]
pub(super) struct Script {
    model: String,
    matched_location: bool,
    wrist: Option<usize>,
    ornament: Option<(usize, &'static str)>,
    vision_quarters: Option<u8>,
    cosmetic: bool,
    fall: Option<u8>,
    excluded: bool,
}

// Generated from stock clothing declarations. Retain both identifiers for
// earrings with distinct clothing assets. Dynamic tint and item callbacks
// must not enter the pristine visual path.
fn ornament_asset(name: &str) -> Option<(usize, &'static str)> {
    Some(match name {
        "Glasses_Eyepatch_Left" => (clothing::LEFT_EYE, "Glasses_Eyepatch_Left"),
        "Glasses_Eyepatch_Right" => (clothing::RIGHT_EYE, "Glasses_Eyepatch_Right"),
        // A monocle changes model and physical ID when moved, but both
        // variants occupy EYES, unlike a left/right eye patch.
        "Glasses_MonocleLeft" => (clothing::EYES, "Glasses_MonocleLeft"),
        "Glasses_MonocleRight" => (clothing::EYES, "Glasses_MonocleRight"),
        "Glasses_Cosmetic_MonocleLeft" => (clothing::EYES, "Glasses_Cosmetic_MonocleLeft"),
        "Glasses_Cosmetic_MonocleRight" => (clothing::EYES, "Glasses_Cosmetic_MonocleRight"),
        "Necklace_Choker" => (clothing::NECK, "Necklace_Choker"),
        "Necklace_Choker_Sapphire" => (clothing::NECK, "Necklace_Choker_Sapphire"),
        "Necklace_Choker_Amber" => (clothing::NECK, "Necklace_Choker_Amber"),
        "Necklace_Choker_Diamond" => (clothing::NECK, "Necklace_Choker_Diamond"),
        "Bracelet_BangleLeftGold" => (clothing::LEFT_WRIST, "Bracelet_BangleLeftGold"),
        "Bracelet_BangleLeftSilver" => (clothing::LEFT_WRIST, "Bracelet_BangleLeftSilver"),
        "Bracelet_ChainLeftGold" => (clothing::LEFT_WRIST, "Bracelet_ChainLeftGold"),
        "Bracelet_ChainLeftSilver" => (clothing::LEFT_WRIST, "Bracelet_ChainLeftSilver"),
        "Bracelet_BangleRightGold" => (clothing::RIGHT_WRIST, "Bracelet_BangleRightGold"),
        "Bracelet_BangleRightSilver" => (clothing::RIGHT_WRIST, "Bracelet_BangleRightSilver"),
        "Bracelet_ChainRightGold" => (clothing::RIGHT_WRIST, "Bracelet_ChainRightGold"),
        "Bracelet_ChainRightSilver" => (clothing::RIGHT_WRIST, "Bracelet_ChainRightSilver"),
        "BellyButton_DangleGold" => (clothing::BELLY_BUTTON, "BellyButton_DangleGold"),
        "BellyButton_DangleGoldRuby" => (clothing::BELLY_BUTTON, "BellyButton_DangleGoldRuby"),
        "BellyButton_DangleSilver" => (clothing::BELLY_BUTTON, "BellyButton_DangleSilver"),
        "BellyButton_DangleSilverDiamond" => (clothing::BELLY_BUTTON, "BellyButton_DangleSilverDiamond"),
        "BellyButton_RingGold" => (clothing::BELLY_BUTTON, "BellyButton_RingGold"),
        "BellyButton_RingGoldDiamond" => (clothing::BELLY_BUTTON, "BellyButton_RingGoldDiamond"),
        "BellyButton_RingGoldRuby" => (clothing::BELLY_BUTTON, "BellyButton_RingGoldRuby"),
        "BellyButton_RingSilver" => (clothing::BELLY_BUTTON, "BellyButton_RingSilver"),
        "BellyButton_RingSilverAmethyst" => (clothing::BELLY_BUTTON, "BellyButton_RingSilverAmethyst"),
        "BellyButton_RingSilverDiamond" => (clothing::BELLY_BUTTON, "BellyButton_RingSilverDiamond"),
        "BellyButton_RingSilverRuby" => (clothing::BELLY_BUTTON, "BellyButton_RingSilverRuby"),
        "BellyButton_StudGold" => (clothing::BELLY_BUTTON, "BellyButton_StudGold"),
        "BellyButton_StudGoldDiamond" => (clothing::BELLY_BUTTON, "BellyButton_StudGoldDiamond"),
        "BellyButton_StudSilver" => (clothing::BELLY_BUTTON, "BellyButton_StudSilver"),
        "BellyButton_StudSilverDiamond" => (clothing::BELLY_BUTTON, "BellyButton_StudSilverDiamond"),
        "Earring_BirdSkull" => (clothing::EARS, "Earring_BirdSkull"),
        "Earring_BoarTusk" => (clothing::EARS, "Earring_BoarTusk"),
        "Earring_Dangly_Diamond" => (clothing::EARS, "Earring_Dangly_Diamond_Both"),
        "Earring_Dangly_Emerald" => (clothing::EARS, "Earring_Dangly_Emerald_Both"),
        "Earring_Dangly_Pearl" => (clothing::EARS, "Earring_Dangly_Pearl_Both"),
        "Earring_Dangly_Ruby" => (clothing::EARS, "Earring_Dangly_Ruby_Both"),
        "Earring_Dangly_Sapphire" => (clothing::EARS, "Earring_Dangly_Sapphire_Both"),
        "Earring_LoopLrg_Gold" => (clothing::EARS, "Earring_LoopLrg_Gold_Both"),
        "Earring_LoopLrg_Silver" => (clothing::EARS, "Earring_LoopLrg_Silver_Both"),
        "Earring_LoopMed_Gold" => (clothing::EARS, "Earring_LoopMed_Gold_Both"),
        "Earring_LoopMed_Silver" => (clothing::EARS, "Earring_LoopMed_Silver_Both"),
        "Earring_LoopSmall_Gold_Both" => (clothing::EARS, "Earring_LoopSmall_Gold_Both"),
        "Earring_LoopSmall_Silver_Both" => (clothing::EARS, "Earring_LoopSmall_Silver_Both"),
        "Earring_Pearl" => (clothing::EARS, "Earring_Pearl_Both"),
        "Earring_Stone_Emerald" => (clothing::EARS, "Earring_Stone_Emerald_Both"),
        "Earring_Stone_Ruby" => (clothing::EARS, "Earring_Stone_Ruby_Both"),
        "Earring_Stone_Sapphire" => (clothing::EARS, "Earring_Stone_Sapphire_Both"),
        "Earring_Stud_Gold" => (clothing::EARS, "Earring_Stud_Gold_Both"),
        "Earring_Stud_Silver" => (clothing::EARS, "Earring_Stud_Silver_Both"),
        "Earring_LoopSmall_Gold_Top" => (clothing::EAR_TOP, "Earring_LoopSmall_Gold_Top"),
        "Earring_LoopSmall_Silver_Top" => (clothing::EAR_TOP, "Earring_LoopSmall_Silver_Top"),
        "NoseRing_Gold" => (clothing::NOSE, "NoseRing_Gold"),
        "NoseRing_Silver" => (clothing::NOSE, "NoseRing_Silver"),
        "NoseStud_Gold" => (clothing::NOSE, "NoseStud_Gold"),
        "NoseStud_Silver" => (clothing::NOSE, "NoseStud_Silver"),
        "Necklace_BoarTusk" => (clothing::NECKLACE, "Necklace_BoarTusk"),
        "Necklace_BoarTusk_Multi" => (clothing::NECKLACE, "Necklace_BoarTusk_Multi"),
        "Necklace_Crucifix" => (clothing::NECKLACE, "Necklace_Crucifix"),
        "Necklace_Gold" => (clothing::NECKLACE, "Necklace_Gold"),
        "Necklace_GoldDiamond" => (clothing::NECKLACE, "Necklace_GoldDiamond"),
        "Necklace_GoldRuby" => (clothing::NECKLACE, "Necklace_GoldRuby"),
        "Necklace_Pearl" => (clothing::NECKLACE, "Necklace_Pearl"),
        "Necklace_Silver" => (clothing::NECKLACE, "Necklace_Silver"),
        "Necklace_SilverCrucifix" => (clothing::NECKLACE, "Necklace_SilverCrucifix"),
        "Necklace_SilverDiamond" => (clothing::NECKLACE, "Necklace_SilverDiamond"),
        "Necklace_SilverSapphire" => (clothing::NECKLACE, "Necklace_SilverSapphire"),
        "Necklace_SkullMammal" => (clothing::NECKLACE, "Necklace_SkullMammal"),
        "Necklace_SkullMammal_Multi" => (clothing::NECKLACE, "Necklace_SkullMammal_Multi"),
        "Necklace_SkullSmall" => (clothing::NECKLACE, "Necklace_SkullSmall"),
        "Necklace_SkullSmall_Multi" => (clothing::NECKLACE, "Necklace_SkullSmall_Multi"),
        "Necklace_Teeth" => (clothing::NECKLACE, "Necklace_Teeth"),
        "Necklace_YingYang" => (clothing::NECKLACE, "Necklace_YingYang"),
        "NecklaceLong_Amber" => (clothing::NECKLACE_LONG, "NecklaceLong_Amber"),
        "NecklaceLong_Gold" => (clothing::NECKLACE_LONG, "NecklaceLong_Gold"),
        "NecklaceLong_GoldDiamond" => (clothing::NECKLACE_LONG, "NecklaceLong_GoldDiamond"),
        "NecklaceLong_Silver" => (clothing::NECKLACE_LONG, "NecklaceLong_Silver"),
        "NecklaceLong_SilverDiamond" => (clothing::NECKLACE_LONG, "NecklaceLong_SilverDiamond"),
        "NecklaceLong_SilverEmerald" => (clothing::NECKLACE_LONG, "NecklaceLong_SilverEmerald"),
        "NecklaceLong_SilverSapphire" => (clothing::NECKLACE_LONG, "NecklaceLong_SilverSapphire"),
        "NecklaceLong_SkullMammal" => (clothing::NECKLACE_LONG, "NecklaceLong_SkullMammal"),
        "NecklaceLong_SkullMammal_Multi" => (clothing::NECKLACE_LONG, "NecklaceLong_SkullMammal_Multi"),
        "NecklaceLong_SkullSmall" => (clothing::NECKLACE_LONG, "NecklaceLong_SkullSmall"),
        "NecklaceLong_SkullSmall_Multi" => (clothing::NECKLACE_LONG, "NecklaceLong_SkullSmall_Multi"),
        "NecklaceLong_Teeth" => (clothing::NECKLACE_LONG, "NecklaceLong_Teeth"),
        "Ring_Right_MiddleFinger_Gold" => (clothing::RIGHT_MIDDLE, "Ring_Right_MiddleFinger_Gold"),
        "Ring_Right_MiddleFinger_GoldDiamond" => (clothing::RIGHT_MIDDLE, "Ring_Right_MiddleFinger_GoldDiamond"),
        "Ring_Right_MiddleFinger_GoldRuby" => (clothing::RIGHT_MIDDLE, "Ring_Right_MiddleFinger_GoldRuby"),
        "Ring_Right_MiddleFinger_Silver" => (clothing::RIGHT_MIDDLE, "Ring_Right_MiddleFinger_Silver"),
        "Ring_Right_MiddleFinger_SilverDiamond" => (clothing::RIGHT_MIDDLE, "Ring_Right_MiddleFinger_SilverDiamond"),
        "Ring_Left_MiddleFinger_Gold" => (clothing::LEFT_MIDDLE, "Ring_Left_MiddleFinger_Gold"),
        "Ring_Left_MiddleFinger_GoldDiamond" => (clothing::LEFT_MIDDLE, "Ring_Left_MiddleFinger_GoldDiamond"),
        "Ring_Left_MiddleFinger_GoldRuby" => (clothing::LEFT_MIDDLE, "Ring_Left_MiddleFinger_GoldRuby"),
        "Ring_Left_MiddleFinger_Silver" => (clothing::LEFT_MIDDLE, "Ring_Left_MiddleFinger_Silver"),
        "Ring_Left_MiddleFinger_SilverDiamond" => (clothing::LEFT_MIDDLE, "Ring_Left_MiddleFinger_SilverDiamond"),
        "Ring_Left_RingFinger_Gold" => (clothing::LEFT_RING, "Ring_Left_RingFinger_Gold"),
        "Ring_Left_RingFinger_GoldDiamond" => (clothing::LEFT_RING, "Ring_Left_RingFinger_GoldDiamond"),
        "Ring_Left_RingFinger_GoldRuby" => (clothing::LEFT_RING, "Ring_Left_RingFinger_GoldRuby"),
        "Ring_Left_RingFinger_Silver" => (clothing::LEFT_RING, "Ring_Left_RingFinger_Silver"),
        "Ring_Left_RingFinger_SilverDiamond" => (clothing::LEFT_RING, "Ring_Left_RingFinger_SilverDiamond"),
        "Ring_Right_RingFinger_Gold" => (clothing::RIGHT_RING, "Ring_Right_RingFinger_Gold"),
        "Ring_Right_RingFinger_GoldDiamond" => (clothing::RIGHT_RING, "Ring_Right_RingFinger_GoldDiamond"),
        "Ring_Right_RingFinger_GoldRuby" => (clothing::RIGHT_RING, "Ring_Right_RingFinger_GoldRuby"),
        "Ring_Right_RingFinger_Silver" => (clothing::RIGHT_RING, "Ring_Right_RingFinger_Silver"),
        "Ring_Right_RingFinger_SilverDiamond" => (clothing::RIGHT_RING, "Ring_Right_RingFinger_SilverDiamond"),
        _ => return None,
    })
}

impl Script {
    pub(super) fn for_item(source: &str, name: &str, stock_loot: bool) -> Option<Self> {
        if source == "clothing" && stock_loot && let Some(asset) = ornament_asset(name) {
            return Some(Self { ornament: Some(asset), ..Self::default() });
        }
        if stock_loot && source == "alarmclockclothing" {
            let (side, variant) = name.strip_prefix("WristWatch_")?.split_once('_')?;
            if !matches!(variant, "ClassicBlack" | "ClassicBrown" | "ClassicMilitary"
                | "ClassicGold" | "DigitalBlack" | "DigitalRed" | "DigitalDress" | "Expensive")
            {
                return None;
            }
            let wrist = match side {
                "Left" => clothing::LEFT_WRIST,
                "Right" => clothing::RIGHT_WRIST,
                _ => return None,
            };
            return Some(Self { wrist: Some(wrist), ..Self::default() });
        }
        (source == "clothing"
            && (stock_loot || matches!(name, "Glasses_Sun" | "Glasses_Aviators"))
            && (name == "Glasses" || name.starts_with("Glasses_")))
            .then(Self::default)
    }

    pub(super) fn capture(&mut self, key: &str, value: &str) {
        match key {
            "DisplayCategory" | "Weight" | "Tags" | "Icon" => (),
            "ItemType" if value == "base:clothing" && self.wrist.is_none() => (),
            "ItemType" if value == "base:alarmclockclothing" && self.wrist.is_some() => (),
            "ClothingExtraSubmenu" | "ClothingItemExtra" | "ClothingItemExtraOption"
            | "MetalValue" | "WorldStaticModel" if self.ornament.is_some() => (),
            "ClothingExtraSubmenu" | "ClothingItemExtra" | "ClothingItemExtraOption"
            | "MetalValue" | "WorldStaticModel" | "AlarmSound" | "SoundRadius"
                if self.wrist.is_some() => (),
                "ClothingItem" if self.model.is_empty()
                    && value.len() <= 128
                    && crate::server::strings::variable(value) =>
                {
                    self.model = value.to_owned()
                }
            "BodyLocation" => self.matched_location = match self.wrist.or(self.ornament.map(|v| v.0)) {
                Some(slot) => value == clothing::BAG_LOCATIONS[slot],
                None => value == "base:eyes",
            },
            "Cosmetic" => self.cosmetic = value.eq_ignore_ascii_case("true"),
            // These scalars live on the signed script. They are not mutable
            // visual fields and do not add bytes to the Clothing record.
            "VisionModifier" if self.wrist.is_none() && value == "0.5" => self.vision_quarters = Some(2),
            "VisionModifier" if self.wrist.is_none() && value == "0.75" => self.vision_quarters = Some(3),
            "VisualAid" if self.wrist.is_none() && value == "true" => (),
            "DiscomfortModifier" if self.model == "Glasses_OldWeldingGoggles" && value == "0.05" => (),
            "ChanceToFall" => self.fall = value.parse().ok(),
            _ => self.excluded = true,
        }
    }
}

impl Definition {
    // A script may construct a registered wearable without a
    // physical creation recipe. Keep item grants and decoding
    // of saved visuals on the separate authenticated path.
    pub(in crate::server::inventory) fn garment_preview(&self) -> bool {
        if self.family != "clothing" || self.hidden || self.cosmetic_slot().is_some() {
            return false;
        }
        let (mut model, mut location) = (false, false);
        for (index, value) in &self.script_values {
            match SCRIPT_PROPERTIES[*index].0 {
                "clothingitem" => model = !value.is_empty(),
                "bodylocation" => location = !value.is_empty(),
                "spawnwith" if !value.is_empty() => return false,
                "oncreate" if !matches!(value.as_str(), "ItemCodeOnCreate.onCreateGasMask"
                    | "ItemCodeOnCreate.onCreateMonogram" | "ItemCodeOnCreate.onCreateLocket"
                    | "ItemCodeOnCreate.onCreateIDCard" | "ItemCodeOnCreate.onCreateIDCardMale"
                    | "ItemCodeOnCreate.onCreateIDCardFemale") => return false,
                _ => (),
            }
        }
        model && location
    }

    pub(in crate::server) fn eyewear_fall(&self) -> Option<u8> {
        self.eyewear_model()?;
        self.eyewear.as_ref()?.fall
    }

    pub(in crate::server) fn eyewear_model(&self) -> Option<&str> {
        let spec = self.eyewear.as_ref()?;
        (!spec.excluded
            && spec.matched_location
            && spec.wrist.is_none()
            && spec.ornament.is_none()
            && spec.cosmetic
            // The half-moon variant uses a different asset identifier.
            // The full item type in its visual remains the registry name.
            && !spec.model.is_empty()
            && (matches!(spec.fall, Some(20 | 50))
                || self.name == "Glasses_SwimmingGoggles" && spec.fall == Some(30))
            && self.weight == 100
            && self.maximum == 10
            && matches!(self.category.as_str(), "Accessory" | "Memento")
            && !self.hidden)
            .then_some(spec.model.as_str())
    }

    pub(in crate::server::inventory) fn digital_watch(&self) -> bool {
        self.tags.iter().any(|tag| tag == "base:digital")
    }

    pub(in crate::server::inventory) fn watch_slot(&self) -> Option<usize> {
        let spec = self.eyewear.as_ref()?;
        let slot = spec.wrist?;
        let (sound, radius) = self.alarm.as_ref()?;
        let premium = self.name.ends_with("_Expensive");
        (!spec.excluded && spec.matched_location && spec.cosmetic && spec.model == self.name
            && self.family == "alarmclockclothing" && !self.hidden
            && sound == "WatchAlarmLoop" && *radius == 7 && spec.fall.is_none()
            && self.maximum == 10 && self.category == "Accessory"
            && self.weight == (if premium { 200 } else { 100 })
            && self.digital_watch() == (premium || self.name.contains("_Digital")))
            .then_some(slot)
    }

    pub(in crate::server::inventory) fn ornament(&self) -> Option<(usize, &'static str)> {
        let spec = self.eyewear.as_ref()?;
        let (slot, model) = spec.ornament?;
        let (weight, vision) = match slot {
            clothing::LEFT_EYE | clothing::RIGHT_EYE => (10, Some(2)),
            clothing::EYES => (50, Some(3)),
            _ => (100, None),
        };
        (!spec.excluded && spec.matched_location && spec.wrist.is_none()
            && spec.cosmetic && spec.model == model && spec.fall.is_none()
            && self.family == "clothing" && !self.hidden
        && spec.vision_quarters == vision && self.weight == weight
        && self.maximum == 10
            && matches!(self.category.as_str(), "Accessory" | "Memento"))
            .then_some((slot, model))
    }

    pub(in crate::server::inventory) fn cosmetic_slot(&self) -> Option<usize> {
        self.eyewear_model().map(|_| clothing::EYES)
            .or_else(|| self.watch_slot())
            .or_else(|| self.ornament().map(|v| v.0))
    }

    pub(in crate::server::inventory) fn new_watch(
        &self, registry: u16, id: i32, condition: u8, hour: f32, alarm: Alarm,
    ) -> Option<Vec<u8>> {
        self.watch_slot()?;
        if alarm.since != -1. || alarm.suppress != -1 {
            return None;
        }
        if self.digital_watch() {
            if !(0..23).contains(&alarm.hour) || !(0..60).contains(&alarm.minute)
                || alarm.minute % 10 != 0
            {
                return None;
            }
        } else if alarm.hour != -1 || alarm.minute != -1 || alarm.enabled {
            return None;
        }
        let mut data = self.cosmetic_image(registry, id, condition, hour, &self.name)?;
        data.extend(alarm.bytes());
        Some(data)
    }

    pub(in crate::server::inventory) fn new_accessory(
        &self, registry: u16, id: i32, condition: u8, hour: f32,
    ) -> Option<Vec<u8>> {
        match self.ornament() {
            Some((_, model)) => self.cosmetic_image(registry, id, condition, hour, model),
            None => self.new_eyewear(registry, id, condition, hour),
        }
    }

    pub(in crate::server::inventory) fn new_eyewear(
        &self,
        registry: u16,
        id: i32,
        condition: u8,
        hour: f32,
    ) -> Option<Vec<u8>> {
        self.cosmetic_image(registry, id, condition, hour, self.eyewear_model()?)
    }

    fn cosmetic_image(
        &self, registry: u16, id: i32, condition: u8, hour: f32, model: &str,
    ) -> Option<Vec<u8>> {
        if id <= 0
            || condition > self.maximum
            || hour.is_sign_negative()
            || !(0.0..=2e8).contains(&hour)
        {
            return None;
        }
        let mut bytes = registry.to_be_bytes().to_vec();
        bytes.push(255);
        bytes.extend(id.to_be_bytes());
        bytes.push(0x48);
        if condition != self.maximum {
            bytes[7] |= 4;
            bytes.push(condition);
        }
        bag_visual(&mut bytes, &self.name, model);
        bytes.extend(0x0200_2000u32.to_be_bytes());
        bytes.extend(0f32.to_be_bytes());
        // Clothing's last wetness update is optional. Pristine cosmetics have
        // no sprite override, dirt, blood, retained water or patch array.
        if hour == 0. {
            bytes.push(0);
        } else {
            bytes.push(16);
            bytes.extend(hour.to_be_bytes());
        }
        Some(bytes)
    }
}
