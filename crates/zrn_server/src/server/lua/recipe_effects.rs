use super::{Lua, Table, ChunkMode};
pub(super) fn install(lua:&Lua, api:&Table)->mlua::Result<()> {
    let card = lua.create_function(|_, n: u8| Ok(crate::server::inventory::recipes::card_name(n)))?;
    lua.load(METHODS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(|_,n:f32|Ok(n))?,card))
}

// Callbacks registered for the same CraftRecipeData.luaCallOnCreate
// dispatch as operator script functions. Only preview identities are
// mutable here. Committed inventories are changed by the host transaction.
const METHODS:&str=r#"
local api,f,card=...
local effects={}
RecipeCodeOnCreate=effects
local function mutable(v)
    return v~=nil and api.editablePreview(v) and not v:getWorldItem() and not api.inResource(v)
end
local function first(list)
    if not list:isEmpty() then return list:get(0) end
end
local function selectFrom(list,match)
    local out=ArrayList.new()
    for i=0,list:size()-1 do
        local item=list:get(i)
        if item and (not match or match(item)) then out:add(item) end
    end
    return out
end
local function each(list,fn)
    for i=0,list:size()-1 do fn(list:get(i),i) end
end
local function tag(value) return function(item) return value~=nil and item:hasTag(value) end end
local function food(v) return v:IsFood() end
local function drain(v) return v:IsDrainable() end
local function keys(...) local keys={...} return function(v) return v:is(keys) end end
local function created(d,p) return selectFrom(d:getAllCreatedItems(),p) end
local function consumed(d,p) return selectFrom(d:getAllConsumedItems(),p) end
local function keep(d,p) return selectFrom(d:getAllKeepInputItems(),p) end
local function input(d,p) return selectFrom(d:getAllInputItems(),p) end
do
    function ServerOptions.getRandomCard() return card(ZombRand(52)) end
    function effects.drawRandomCard(data,who)
        api.recipeSpeech(who,4,getText(ServerOptions.getRandomCard()))
    end
    local faces={4,6,8,10,12,20,100}
    function effects.rollDice(data,who)
        local die=first(keep(data))
        if not die then return end
        local roll=0
        for _,sides in ipairs(faces) do
            local key=sides==100 and 'D00' or 'D'..sides
            if die:hasTag(ItemTag[key]) then roll=1+ZombRand(sides) break end
        end
        api.recipeSpeech(who,1,tostring(roll),getText('IGUI_RollDice',die:getDisplayName()))
    end
end
do
    local function smelt(d,units)
        local prior=first(consumed(d,drain))
        local result=first(created(d,drain))
        if not mutable(result) then return end
        local remaining=prior and prior:getCurrentUses() or 0
        result:setCurrentUses(math.min(result:getMaxUses(),remaining+units))
    end
    for size,n in pairs({Small=1,Medium=2,MediumPlus=3,Large=4,Ingot=12}) do
        effects['smeltIronOrSteel'..size]=function(d) smelt(d,n) end
    end
end
local function recipient(who)
    if not api.isPreviewActor(who) then return end
    local inv=who:getInventory()
    if api.isScratchContainer(inv) then return inv end
end
local function newItem(typeName)
    if not typeName then return end
    local v=InventoryItemFactory.CreateItem(typeName)
    if mutable(v) and not v:getContainer() then return v end
end
local function give(who,item)
    local inv=recipient(who)
    if not inv then return end
    if type(item)=='string' or type(item)=='table' and not item.getFullType then item=newItem(item) end
    if mutable(item) and not item:getContainer() and inv:AddItem(item)==item then return item end
end
local function recolor(result,c)
    if not mutable(result) then return end
    result:setColorRed(c.r) result:setColorGreen(c.g) result:setColorBlue(c.b)
    result:setColor(c)
    result:setCustomColor(true)
    local visual=result:getVisual()
    if visual and visual.setTint then
        visual:setTint(ImmutableColor.new(c.r,c.g,c.b,result.family=='clothing' and 1 or c.a))
    end
end
local function clothing(v)
    return v.family=='clothing' or v.family=='alarmclockclothing'
end
local function wholeParts(v)
    return math.max(1,v:getNbrOfCoveredParts()-v:getHolesNumber()-v:getPatchesNumber())
end
local function buckle(who,v)
    if v:hasTag(ItemTag.BUCKLE) then give(who,ItemKey.Normal.BUCKLE) end
end
local fabrics={
    Cotton={material='Base.RippedSheets',materialDirty='Base.RippedSheetsDirty'},
    Denim={material='Base.DenimStrips',materialDirty='Base.DenimStripsDirty'},
    Leather={material='Base.LeatherStrips',materialDirty='Base.LeatherStripsDirty'}
}
function effects.ripClothing(data,who)
    if not recipient(who) then return end
    local item=first(consumed(data,clothing))
    if not item or not item.getNbrOfCoveredParts then return end
    local catalog=ClothingRecipesDefinitions and ClothingRecipesDefinitions.FabricType or fabrics
    local spec=catalog[item:getFabricType()]
    if not spec then return end
    local maximum=wholeParts(item)
    local count=ZombRand(math.min(2,maximum),maximum+1)+math.floor(who:getPerkLevel(Perks.Tailoring)/2)
    local dirt=f(item:getDirtiness()+item:getBloodLevel())
    local life=f(1-f(math.min(100,dirt)/100))
    for _=1,math.min(maximum,math.max(1,count)) do
        local dirty=ZombRand(99)+1<=dirt
        local piece=newItem(dirty and spec.materialDirty or spec.material)
        if piece and not dirty and piece:is(ItemKey.Normal.RIPPED_SHEETS) then
            piece:getModData().filterLife=life
        end
        if piece then give(who,piece) end
    end
    buckle(who,item)
end
function effects.pickAramidThread(data,who)
    local item=first(consumed(data,tag(ItemTag.PICK_ARAMID_THREAD)))
    local out=first(data:getAllCreatedItems())
    if not recipient(who) or not item or not clothing(item) or not item.getNbrOfCoveredParts
        or not mutable(out) then return end
    local n=wholeParts(item)
    local skill=math.floor(who:getPerkLevel(Perks.Tailoring)/2)
    out:setCurrentUses(math.max(1,math.min(10,ZombRand(n,n*2+skill))))
    buckle(who,item)
end
function effects.sewHideJacket(data,who)
    local item=first(data:getAllCreatedItems())
    if not recipient(who) or not mutable(item) then return end
    local visual=item:getVisual()
    if not visual or not visual.setBaseTexture then return end
    local skill=who:getPerkLevel(Perks.Tailoring)
    local choice=skill>=6 and ZombRand(21)<skill and 1 or 0
    visual:setBaseTexture(choice)
    visual:setTextureChoice(choice)
end
local function remove(who,v)
    local inv=recipient(who)
    if not inv then return end
    -- The String and ItemKey overloads delegate to the add helper in 42.22.2.
    if type(v)=='string' or type(v)=='table' and v.itemType then return give(who,v) end
    if mutable(v) and v:getContainer()==inv then inv:Remove(v) end
end
function effects.untieHeadband(data,who)
    local old=first(data:getAllConsumedItems())
    if not recipient(who) or not old or not clothing(old) or not old.isDirty then return end
    if old:isDirty() or old:isBloody() then
        remove(who,first(data:getAllCreatedItems()))
        give(who,ItemKey.Normal.LEATHER_STRIPS_DIRTY)
    end
end
function effects.assignRagFilterLife(data,who)
    local mask=first(data:getAllCreatedItems())
    local rag=first(data:getAllDestroyInputItems())
    if not rag or not mutable(mask) or not clothing(mask) or not mask.setUsedDelta then return end
    local value=rag:getModData().filterLife
    value=type(value)=='number' and f(value) or 1
    mask:getModData().filterLife=value
    mask:setUsedDelta(value)
    mask:setCurrentUsesFloat(value)
end
local gems={
    {'DIAMOND_JEWELLERY','DIAMOND',1},
    {'TWO_DIAMOND_JEWELLERY','DIAMOND',2},
    {'EMERALD_JEWELLERY','EMERALD',1},
    {'TWO_EMERALD_JEWELLERY','EMERALD',2},
    {'RUBY_JEWELLERY','RUBY',1},
    {'TWO_RUBY_JEWELLERY','RUBY',2},
    {'SAPPHIRE_JEWELLERY','SAPPHIRE',1},
    {'TWO_SAPPHIRE_JEWELLERY','SAPPHIRE',2},
    {'AMETHYST_JEWELLERY','AMETHYST',1},
}
function effects.scrapJewellery(data,who)
    if not recipient(who) then return end
    each(data:getAllConsumedItems(),function(item)
        for _,row in ipairs(gems) do
            local label=ItemTag[row[1]]
            if label and item:hasTag(label) then
                for _=1,row[3] do give(who,ItemKey.Normal[row[2]]) end
            end
        end
    end)
end
function effects.minorCondition(data,who)
    if not recipient(who) then return end
    local recipe=data:getRecipe()
    local perk=recipe:getHighestRelevantSkill(who) or recipe:getHighestRelevantSkillFromXpAward(who)
    local level=perk and who:getPerkLevel(perk) or 0
    each(data:getAllCreatedItems(),function(v)
        if not mutable(v) then return end
        local max=v:getConditionMax()
        local percent=math.max(5,math.min(100,ZombRand(5+level*10,10+level*20)))
        local n=math.max(f(max*f(percent/100)),f(max/2))
        v:setCondition(level>=10 and max or math.floor(n+0.5))
    end)
end
local canned={
    'CANNED_BOLOGNESE_OPEN','CANNED_CARROTS_OPEN','CANNED_CHILI_OPEN','CANNED_CORN_OPEN',
    'CANNED_FRUIT_COCKTAIL_OPEN','CANNED_PEACHES_OPEN','CANNED_PEAS_OPEN','CANNED_PINEAPPLE_OPEN',
    'CANNED_POTATO_OPEN','CANNED_TOMATO_OPEN','DOGFOOD_OPEN','OPEN_BEANS',
}
local function unlabeled(who,texture)
    if not recipient(who) then return end
    local item=give(who,ItemKey.Food[canned[1+ZombRand(#canned)]])
    if not item or not food(item) then return end
    item:setTexture(api.scriptTexture(texture))
    item:getModData().NoLabel=true
    return item
end
function effects.openMysteryCan(data,who)
    local item=unlabeled(who,'Item_CannedUnlabeled_Open')
    if not item then return end
    item:setWorldStaticModel(ModelKey.TIN_CAN_EMPTY)
    item:setStaticModel(ModelKey.MYSTERY_CAN_OPEN)
end
function effects.openDentedCan(data,who)
    local item=unlabeled(who,'Item_CannedUnlabeled_Gross')
    if not item then return end
    local model=ModelKey.DENTED_CAN_OPEN
    if ZombRand(10)==0 then
        item:setAge(item:getOffAgeMax())
        item:setRotten(true)
        model=ModelKey.DENTED_CAN_OPEN_GROSS
    elseif ZombRand(10)~=0 then
        item:setAge(ZombRand(item:getOffAge(),item:getOffAgeMax()))
    end
    if not item:isFresh() and ZombRand(4)==0 then
        item:setPoisonPower(ZombRand(10))
        item:setPoisonDetectionLevel(ZombRand(5))
    end
    item:setStaticModel(model)
    item:setWorldStaticModel(model)
end
function effects.scratchTicket(data,who)
    local ticket=first(created(data,function(v) return v:IsLiterature() end))
    if not mutable(ticket) then return end
    ticket:getModData().scratched=true
    if ZombRand(5)==0 then
        ItemCodeOnCreate.scratchTicketWinner(ticket)
    else
        ticket:setName(Translator.getText('IGUI_ScratchingTicketNameLoser',ticket:getDisplayName()))
        ticket:setTexture(api.scriptTexture('Item_ScratchTicket_Loser'))
        ticket:setWorldStaticModel(ModelKey.SCRATCH_TICKET_LOSER)
    end
end
function effects.cutFish(data,who)
    local fish=first(consumed(data,food))
    if not fish or not recipient(who) then return end
    local weight=fish:getActualWeight()
    local hunger=math.max(fish:getBaseHunger(),fish:getHungChange())
    local month=getGameTime():getMonth()
    local chance=month==3 and 2 or (month==2 or month==4) and 4 or 10
    local roe=0
    if ZombRand(chance)==0 then
        local name=fish:getDisplayName()
        if name:find(Translator.getText('IGUI_Fish_Legendary'),1,true) then roe=f(0.15)
        elseif name:find(Translator.getText('IGUI_Fish_Big'),1,true) then roe=f(0.1)
        else roe=f(0.05) end
    end
    local function feed(item,n)
        item:setBaseHunger(n)
        item:setHungChange(n)
    end
    if not fish:isCooked() then
        local guts=newItem(ItemKey.Food.FISH_GUTS)
        if guts and food(guts) then
            guts:setWeight(f(weight*f(0.1)))
            feed(guts,math.max(guts:getBaseHunger(),guts:getHungChange()))
            give(who,guts)
        end
        if roe>0 then
            local sac=newItem(ItemKey.Food.FISH_ROE_SAC)
            if sac and food(sac) then
                sac:setWeight(f(weight*roe))
                feed(sac,f(hunger*roe))
                give(who,sac)
            end
        end
    end
    each(created(data,food),function(item)
        if not mutable(item) then return end
        feed(item,f(hunger/2))
        item:setActualWeight(f(f(weight*f(f(0.1)+roe))/2))
        item:setWeight(item:getActualWeight())
        item:setCustomWeight(true)
        item:setCarbohydrates(f(fish:getCarbohydrates()/2))
        item:setLipids(f(fish:getLipids()/2))
        item:setProteins(f(fish:getProteins()/2))
        item:setCalories(f(fish:getCalories()/2))
        item:setCooked(fish:isCooked())
    end)
end
function effects.setEcruColor(data)
    recolor(data:getFirstCreatedItem(),Color.new(f(0.76),f(0.7),f(0.5)))
end
local function inherited(data)
    local item=data:getFirstInputItemWithFlag('InheritColor')
    if item then return item:getColor() end
    local sample=data:getFirstInputFluidWithFlag('InheritColor')
    if sample then return sample:getColor() end
end
function effects.inheritColorFromMaterial(data)
    local c=inherited(data)
    if not c then return end
    local out=data:getAllCreatedItems()
    if out:isEmpty() then out=data:getAllInputItemsWithFlag('IsNotWorn') end
    each(out,function(v) recolor(v,c) end)
end
local function nameFood(d,bowl)
    local dest=created(d,food)
    each(consumed(d,food),function(item)
        local name=item:getDisplayName()
        if bowl then
            local evolved=item:getEvolvedRecipeName()
            if not item:isCustomName() and evolved and evolved~='' then name=evolved
            elseif name and name:find('Pasta',1,true) then name='Pasta'
            elseif name and name:find('Rice',1,true) then name='Rice' end
        end
        if not name or name=='' then return end
        each(dest,function(result)
            if mutable(result) then
                result:setName(getText(bowl and 'Tooltip_food_Bowl' or 'Tooltip_food_Slice',name))
                result:setCustomName(true)
            end
        end)
    end)
end
function effects.inheritFoodNameBowl(d) nameFood(d,true) end
function effects.inheritFoodDisplayName(d) nameFood(d,false) end
function effects.name_muffins(data)
    local source=first(data:getAllConsumedItems())
    if source and source:haveExtraItems() then
        each(created(data,food),function(v) if mutable(v) then v:setName(source:getDisplayName()) end end)
    end
end
function effects.makeCoffee(data)
    local v=data:getFirstCreatedItem()
    if not mutable(v) or not food(v) then return end
    v:setName(getText('ContextMenu_FoodType_Coffee')..' '..getText('ContextMenu_EvolvedRecipe_HotDrink'))
    v:addExtraItem(ItemKey.Food.COFFEE_2)
    v:setCooked(true) v:setHeat(2.5)
    v:setBaseHunger(f(-0.05)) v:setHungChange(f(-0.05)) v:setFatigueChange(-0.25)
    local entries=data:getAllConsumedItems()
    if not entries:isEmpty() then entries:set(0,v) end
end
local nutrients={'BaseHunger','Calories','Carbohydrates','Proteins','Lipids'}
local function copyFood(data,list)
    local out=data:getFirstCreatedItem()
    if not mutable(out) or not food(out) then return end
    local totals={0,0,0,0,0}
    each(list,function(v)
        if food(v) and (not v:isSpice() or v:is(ItemKey.Food.FISH_ROE)) then
            for i,key in ipairs(nutrients) do totals[i]=f(totals[i]+v['get'..key](v)) end
        end
    end)
    for i,key in ipairs(nutrients) do out['set'..key](out,totals[i]) end
    out:setHungChange(totals[1])
    return out
end
function effects.makeOmelette(data)
    copyFood(data,consumed(data,tag(ItemTag.EGG)))
end
local function lidCondition(who,lid,result)
    local level=who:getPerkLevel(Perks.Cooking)
    result:getModData().LidCondition=lid:getCondition()-(ZombRand(11)>=level and 1 or 0)
end
function effects.makeJar(data,who)
    local lid=first(consumed(data,keys(ItemKey.Normal.JAR_LID)))
    if not lid or not api.isPreviewActor(who) then return end
    local out=copyFood(data,consumed(data,food))
    if out then
        lidCondition(who,lid,out)
        out:setCustomWeight(true)
        out:setWeight(f(0.8))
    end
end
function effects.applyLidCondition(data,who)
    local jar=first(data:getAllConsumedItems())
    if not jar or not recipient(who) then return end
    local n=rawget(jar:getModData(),'LidCondition')
    if type(n)~='number' or n==-1 then n=9 end
    local lid=newItem(ItemKey.Normal.JAR_LID)
    if lid then lid:setCondition(n) give(who,lid) end
end
function effects.openMacAndCheese(data)
    local v=first(created(data,tag(ItemTag.PASTA)))
    if mutable(v) and food(v) then v:copyFoodFromSplit(v,6) end
end
function effects.copyKey(data)
    local source=first(input(data,tag(ItemTag.BUILDING_KEY)))
    local target=data:getFirstCreatedItem()
    if source and mutable(target) then target:setKeyId(source:getKeyId()) end
end
function effects.createLogStack(data)
    local out=data:getFirstCreatedItem()
    if not mutable(out) then return end
    local rows={}
    each(consumed(data,tag(ItemTag.ROPE)),function(v,i) rows[i]=v:getFullType() end)
    out:getModData().ropeItems=rows
end
local function unpackItems(who,rows,n,prefix,match)
    local inv=recipient(who)
    if not inv or type(rows)~='table' or type(n)~='number' or n<1 or n>128 or n%1~=0 then return false end
    local items={}
    for i=0,n-1 do
        local key=rawget(rows,prefix and prefix..i or i)
        if type(key)~='string' or key=='' then return false end
        local item=newItem(key)
        if not item or match and not match(item) then return false end
        items[#items+1]=item
    end
    for i,item in ipairs(items) do
        if not give(who,item) then
            for j=i-1,1,-1 do inv:Remove(items[j]) end
            return false
        end
    end
    return true
end
function effects.splitLogStack(data,who)
    local log=first(data:getAllConsumedItems())
    local rows=log and log:getModData().ropeItems
    if type(rows)~='table' then return end
    local n=0
    for _ in pairs(rows) do n=n+1 end
    unpackItems(who,rows,n,nil,tag(ItemTag.ROPE))
end
function effects.placeInBox(data)
    local box=data:getFirstCreatedItem()
    if not mutable(box) then return end
    local fields=box:getModData()
    each(consumed(data,drain),function(v,i) fields['drainable'..i]=v:getCurrentUsesFloat() end)
end
function effects.unpackBox(data)
    local box=first(data:getAllConsumedItems())
    if not box then return end
    local fields=box:getModData()
    each(created(data,drain),function(v,i)
        local delta=rawget(fields,'drainable'..i)
        if mutable(v) and type(delta)=='number' and delta>=0 and delta<=1 then v:setCurrentUsesFloat(delta) end
    end)
end
function effects.placeItemTypeInBox(data)
    local box=data:getFirstCreatedItem()
    if not mutable(box) then return end
    local fields,items=box:getModData(),data:getAllConsumedItems()
    each(items,function(v,i) fields['packedItem'..i]=v:getFullType() end)
    if not items:isEmpty() then fields.numberOfPackedItems=items:size() end
end
function effects.unpackItemTypeFromBox(data,who)
    local box=first(data:getAllConsumedItems())
    if not box then return end
    local fields=box:getModData()
    if unpackItems(who,fields,fields.numberOfPackedItems,'packedItem') then data:getToOutputItems():clear() end
end
function effects.fixFishingRope(data)
    local result=data:getFirstCreatedItem()
    if not mutable(result) then return end
    local fields=result:getModData()
    each(data:getAllConsumedItems(),function(v)
        if v:hasTag(ItemTag.FISHING_LINE) then fields.fishing_LineType=v:getFullType() end
        if v:hasTag(ItemTag.FISHING_HOOK) then fields.fishing_HookType=v:getFullType() end
    end)
end
function effects.dismantleFishingNet(data)
    local out=data:getFirstCreatedItem()
    if mutable(out) then out:setCurrentUses(ZombRand(1,6)) end
end
function effects.makeSushi(data,who)
    if not recipient(who) then return end
    local rice=consumed(data,tag(ItemTag.RICE_RECIPE))
    if rice:isEmpty() then return end
    local inputs,needed=data:getRecipe():getInputs(),0
    for i=0,inputs:size()-1 do
        local line=inputs:get(i)
        if line:isCookedFoodItem() and line:getItemTags():contains(ItemTag.RICE_RECIPE) then
            needed=f(line:getAmount()/100)
            break
        end
    end
    for i=0,rice:size()-1 do
        local v=rice:get(i)
        if not food(v) then return end
        local n=math.abs(v:getHungChange())
        if f(n-needed)>f(0.01) then break end
        local empty=newItem(v:getReplaceOnUseFullType())
        if empty then empty:setCondition(v:getCondition()) give(who,empty) end
        needed=f(needed-n)
        if needed<=f(0.01) then break end
    end
end
function effects.refillLighter(data)
    local lighter,fluid=first(data:getAllKeepInputItems()),first(data:getAllConsumedItems())
    if mutable(lighter) and drain(lighter) and fluid and drain(fluid) then
        lighter:setCurrentUsesFloat(f(fluid:getCurrentUsesFloat()+f(0.3)))
    end
end
function effects.refillLighterGasoline(data)
    local lighter=first(data:getAllKeepInputItems())
    if mutable(lighter) and drain(lighter) then lighter:setCurrentUses(lighter:getMaxUses()) end
end
function effects.addToPack(data)
    local pack=first(keep(data,drain))
    if mutable(pack) then pack:setCurrentUses(pack:getCurrentUses()+1) end
end
function effects.torchBatteryInsert(data)
    local battery,v=first(data:getAllConsumedItems()),first(data:getAllKeepInputItems())
    if not battery or not drain(battery) or not mutable(v) then return end
    if drain(v) then v:setCurrentUsesFrom(battery)
    elseif v:getDeviceData() then v:getDeviceData():setPower(battery:getCurrentUsesFloat()) end
end
local function battery(who,amount)
    local cell=newItem(ItemKey.Drainable.BATTERY)
    if cell and drain(cell) then cell:setCurrentUsesFloat(amount) give(who,cell) end
end
function effects.dismantleFlashlight(data,who)
    if not recipient(who) then return end
    each(consumed(data,drain),function(v)
        local power=v:getCurrentUsesFloat()
        if power>0 and (v:hasTag(ItemTag.FLASHLIGHT) or v:hasTag(ItemTag.USES_BATTERY)) then battery(who,power) end
    end)
end
local function baseParts(who)
    local choices={ItemKey.Normal.ELECTRONICS_SCRAP,ItemKey.Normal.ELECTRIC_WIRE,ItemKey.Normal.ALUMINUM_FRAGMENTS}
    for _=1,ZombRand(3) do give(who,choices[1+ZombRand(3)]) end
end
local function recover(who,success,...)
    for _,key in ipairs({...}) do
        if ZombRand(100)<success then give(who,key) end
    end
end
local function dismantleRadio(data,who,inv)
    local success=50+who:getPerkLevel(Perks.Electricity)*5
    baseParts(who)
    recover(who,success,ItemKey.Normal.AMPLIFIER,ItemKey.Normal.LIGHT_BULB,ItemKey.Normal.RADIO_RECEIVER)
    each(data:getAllConsumedItems(),function(v)
        local device=api.takePreviewRadioParts(v)
        if device then
            device:getBattery(inv)
            device:addHeadphonesToInventory(inv)
        end
    end)
end
local function dismantleRadioTwoWay(data,who,inv)
    local success=50+who:getPerkLevel(Perks.Electricity)*5
    recover(who,success,ItemKey.Normal.RADIO_TRANSMITTER,ItemKey.Normal.LIGHT_BULB_GREEN)
    dismantleRadio(data,who,inv)
end
local function dismantleRadioTV(data,who)
    local success=50+who:getPerkLevel(Perks.Electricity)*5
    baseParts(who)
    recover(who,success,ItemKey.Normal.AMPLIFIER,ItemKey.Normal.LIGHT_BULB)
    if not first(data:getAllConsumedItems()):is(ItemKey.Radio.TV_ANTIQUE) then
        recover(who,success,ItemKey.Normal.LIGHT_BULB_RED,ItemKey.Normal.LIGHT_BULB_GREEN)
    end
end
function effects.dismantleElectronics(data,who)
    local inv=recipient(who)
    if not inv then return end
    local k=ItemKey.Radio
    each(data:getAllConsumedItems(),function(v)
        if v:is(k.RADIO_RED,k.RADIO_BLACK) then dismantleRadio(data,who,inv) end
        if v:is(k.WALKIE_TALKIE_1,k.WALKIE_TALKIE_2,k.WALKIE_TALKIE_3,k.WALKIE_TALKIE_4,
            k.WALKIE_TALKIE_5,k.MAN_PACK_RADIO,k.HAM_RADIO_1,k.HAM_RADIO_2) then
            dismantleRadioTwoWay(data,who,inv)
        end
        if v:is(k.TV_ANTIQUE,k.TV_WIDE_SCREEN,k.TV_BLACK) then dismantleRadioTV(data,who) end
    end)
end
local function radioValue(low,high,perk)
    local delta=f(f(high)-f(low))
    return f(ZombRandFloat(f(delta*f((perk-1)/10)),f(delta*f(perk/10)))+f(low))
end
function effects.radioCraft(data,who)
    local item=first(data:getAllCreatedItems())
    if not recipient(who) or not mutable(item) or item.family~='radio' then return end
    local device=item:getDeviceData()
    if not device or device:getParent()~=item then return end
    local level=who:getPerkLevel(Perks.Electricity)
    local inverse=11-level
    device:setUseDelta(radioValue(0.007,0.3,inverse))
    device:setBaseVolumeRange(radioValue(8,16,level))
    device:setMinChannelRange(math.floor(radioValue(200,88000,inverse)))
    device:setMaxChannelRange(math.floor(radioValue(108000,1000000,level)))
    device:setTransmitRange(math.floor(radioValue(500,5000,level)))
    device:setHasBattery(false)
    device:setPower(0)
    if level==10 and ZombRand(100)<25 then
        device:setIsHighTier(true)
        device:setTransmitRange(math.floor(radioValue(5500,7500,level)))
        device:setUseDelta(radioValue(0.002,0.007,level))
    end
end
function effects.dismantleMiscElectronics(data,who)
    if not recipient(who) then return end
    each(data:getAllConsumedItems(),function(v)
        local radio=v:getDeviceData()
        if ((radio and radio:getIsBatteryPowered()) or v:hasTag(ItemTag.USES_BATTERY))
            and v:getCurrentUsesFloat()>0 then battery(who,v:getCurrentUsesFloat())
        elseif v:is(ItemKey.Normal.REMOTE) and ZombRand(100)<60 then battery(who,ZombRandFloat(0.01,1)) end
    end)
end
local function vessel(v)
    if not mutable(v) then return end
    local c=v:getFluidContainer()
    if api.writableFluid(c) then return c end
end
function effects.makeMilkFromPowder(data)
    local c=vessel(first(data:getAllKeepInputItems()))
    if c and Fluid.AnimalMilk then c:addFluid(Fluid.AnimalMilk,c:getCapacity()) end
end
function effects.purifyWater(data)
    local c=vessel(first(data:getAllKeepInputItems()))
    if not c or not Fluid.TaintedWater or not Fluid.Water then return end
    local tainted=c:contains(Fluid.TaintedWater) and c:getAmount() or 0
    -- A partial conversion would need a mixed-fluid vessel.
    if tainted<=0 or tainted>1 or c.locked or not c.opened then return end
    if c.whitelist and not c.whitelist:allows(Fluid.Water)
        or c.blacklist and c.blacklist:allows(Fluid.Water) then return end
    c:adjustSpecificFluidAmount(Fluid.TaintedWater,0)
    c:addFluid(Fluid.Water,tainted)
end
function effects.openWaterCan(data,who)
    if not recipient(who) then return end
    local can=newItem(ItemKey.Normal.WATER_RATION_CAN_EMPTY)
    local c=vessel(can)
    if c and c:canAddFluid(Fluid.Water) then c:addFluid(Fluid.Water,f(0.3)) give(who,can) end
end
function effects.refillBlowTorch(data)
    local result=first(data:getAllCreatedItems())
    local old=first(data:getAllConsumedItems())
    local tank=first(data:getAllKeepInputItems())
    if not mutable(result) or not result.drain or not old or not old.drain
        or not mutable(tank) or not tank.drain or result==tank or old==tank then return end
    local scale=ZomboidGlobals and ZomboidGlobals.refillBlowtorchPropaneAmount or 70
    if type(scale)~='number' or not (scale>0 and scale<math.huge) then return end
    local maximum=result:getMaxUses()*scale
    if maximum<=0 or maximum==math.huge then return end
    result:setCurrentUsesFloat(old:getCurrentUsesFloat())
    result:setCondition(old:getCondition())
    local amount=result:getCurrentUsesFloat()*maximum
    local transfer=math.min(maximum-amount,tank:getCurrentUses())
    if transfer>0 then
        result:setCurrentUsesFloat(f((amount+transfer)/maximum))
        tank:setCurrentUses(math.floor(tank:getCurrentUses()-transfer+0.5))
        tank:syncItemFields()
    end
    result:syncItemFields()
end
do
local function garment(v) return v:IsClothing() and v.setFilterType~=nil end
local function refresh(v,model)
    if model then
        v:setWorldStaticModel(model:getWorldStaticModel())
        v:setStaticModel(model:getStaticModel())
    end
    local player=v:getPlayer()
    if api.isPreviewPlayer(player) and player:isEquipped(v) and player.resetModelNextFrame then
        player:resetModelNextFrame()
    end
end
local function attach(data,filter)
    local suit=first(data:getAllKeepInputItems())
    local item=first(data:getAllDestroyInputItems())
    if not mutable(suit) or not garment(suit) or not mutable(item) or item==suit then return end
    local life,key
    if item:is(ItemKey.Normal.RIPPED_SHEETS) then
        if not filter or not ItemKey.Drainable.RAG_FILTER then return end
        key=ItemKey.Drainable.RAG_FILTER:id()
        life=rawget(item:getModData(),'filterLife')
        if type(life)~='number' then life=1 end
    else
        if not item.drain then return end
        key,life=item:getFullType(),item:getCurrentUsesFloat()
    end
    if not (life>=0 and life<=1) then return end
    if filter then suit:setFilterType(key) else suit:setTankType(key) end
    suit:setUsedDelta(f(life))
    suit:setCurrentUsesFloat(suit:getUsedDelta())
    refresh(suit,suit:getScriptItem())
end
local function detach(data,who,filter)
    local suit=first(keep(data,garment))
    if not mutable(suit) or not recipient(who) then return end
    local key
    if filter then key=suit:getFilterType() else key=suit:getTankType() end
    local output=newItem(key)
    if not output or not output.drain then return end
    local life=suit:getUsedDelta()
    if not (life>=0 and life<=1) then return end
    if output:is(ItemKey.Drainable.RAG_FILTER) then
        if life>=f(0.3) then
            output=newItem(ItemKey.Normal.RIPPED_SHEETS)
            if output then rawset(output:getModData(),'filterLife',life) end
        else
            output=newItem(ItemKey.Normal.RIPPED_SHEETS_DIRTY)
        end
    else
        output:setCurrentUsesFloat(life)
    end
    local alt=suit:getWithoutDrainable()
    local model=alt and alt~='' and newItem(alt)
    if not output or not give(who,output) then return end
    suit:setCurrentUses(0)
    if filter then suit:setNoFilter() else suit:setNoTank() end
    refresh(suit,model)
end
function effects.addGasFilter(data) attach(data,true) end
function effects.addOxygenTank(data) attach(data,false) end
function effects.removeGasFilter(data,who) detach(data,who,true) end
function effects.removeOxygenTank(data,who) detach(data,who,false) end
end
function effects.refillHurricaneLantern(data)
    local result=first(created(data,drain))
    local fuel=first(keep(data,function(item)
        local fc=vessel(item)
        return fc and fc:contains(Fluid.Petrol)
    end))
    local d=ItemKey.Drainable
    local lantern=first(consumed(data,keys(d.LANTERN_HURRICANE,d.LANTERN_HURRICANE_COPPER,
        d.LANTERN_HURRICANE_FORGED,d.LANTERN_HURRICANE_GOLD)))
    if not mutable(result) or not lantern or not fuel then return end
    local fc=vessel(fuel)
    local uses=math.floor(result:getMaxUses()/10)
    if uses<=0 then return end
    result:setCurrentUses(lantern:getCurrentUses()+uses)
    while result:getCurrentUses()<result:getMaxUses() and fc:getAmount()>=f(0.1) do
        local previous=result:getCurrentUses()
        result:setCurrentUses(math.min(previous+uses,result:getMaxUses()))
        if previous>=result:getCurrentUses() then break end
        fc:adjustAmount(f(fc:getAmount()-f(0.1)))
    end
end
local function repair(data,who,factor)
    local v=data:getFirstInputItemWithFlag('IsDamaged')
    if not api.isPreviewActor(who) or not mutable(v) then return end
    local level=who:getPerkLevel(Perks.Maintenance)
    local n=v:getHaveBeenRepaired()
    v:setHaveBeenRepaired(n+1)
    local fail=25-factor*5+2*n+(level>0 and -level*5 or 10)
    if ZombRand(100)<=math.min(95,math.max(0,fail)) then v:incrementCondition(-1)
    else
        local proportion=f(f(f(factor*10*f(1/math.max(1,n)))+math.min(25,level*5))/100)
        v:incrementCondition(math.floor(math.max(1,f((v:getConditionMax()-v:getCondition())*proportion))))
    end
end
function effects.genericFixing(data,who) repair(data,who,1) end
function effects.genericBetterFixing(data,who) repair(data,who,2) end
function effects.genericEvenBetterFixing(data,who) repair(data,who,3) end
function effects.slightlyMoreDurable(data)
    local out=data:getFirstCreatedItem()
    if mutable(out) and not consumed(data,tag(ItemTag.INFERIOR_BINDING)):isEmpty() then out:incrementCondition(1) end
end
"#;
