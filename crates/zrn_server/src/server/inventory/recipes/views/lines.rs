//! Read-only projections of validated item lines. Keep the original recipe
//! order even where the planner expands one line into many physical slots.
use super::*;
use mlua::Function;

#[derive(Clone)]
pub(in crate::server::inventory::recipes) struct Line {
    text: String,
    consume: Option<String>,
    input: bool,
    count: u8,
    types: Vec<String>,
    default_item: Option<String>,
    patterns: Vec<(String, Vec<String>)>,
}

impl Recipe {
    pub(in crate::server::inventory::recipes) fn consume_from_last(&mut self, line: &str) -> Option<()> {
        let parent = Arc::make_mut(&mut self.lines).last_mut()?;
        if !parent.input || parent.count != 1 || parent.consume.is_some() { return None; }
        parent.consume = Some(line.to_owned());
        Some(())
    }
    pub(in crate::server::inventory::recipes) fn push_line(
        &mut self,
        defs: &Definitions,
        raw: &str,
        count: usize,
        input: bool,
        items: impl IntoIterator<Item = u16>,
    ) -> Option<()> {
        let types = items
            .into_iter()
            .map(|id| Some(format!("Base.{}", defs.loot_definition(id)?.name)))
            .collect::<Option<Vec<_>>>()?;
        if types.is_empty() {
            return None;
        }
        let full = |id| Some(format!("Base.{}", defs.loot_definition(id)?.name));
        let mut default_item = None;
        let mut patterns = Vec::new();
        if !input {
            if !raw.split_ascii_whitespace().any(|part| part.starts_with("mapper:")) {
                default_item = types.first().cloned();
            } else if !self.opened.is_empty() {
                for (&from, &to) in &self.opened {
                    patterns.push((full(to)?, vec![full(from)?]));
                }
            } else {
                let key = raw.split_ascii_whitespace().find_map(|s| s.strip_prefix("mapper:"))?;
                let mapping = self.mappings.get(key)?;
                if let Some(item) = mapping.default {
                    default_item = Some(full(item)?);
                }
                for (result, pattern) in &mapping.entries {
                    patterns.push((full(*result)?, pattern.iter().copied().map(full)
                        .collect::<Option<Vec<_>>>()?));
                }
            }
        }
        Arc::make_mut(&mut self.lines).push(Line {
            text: raw.to_owned(),
            consume: None,
            input,
            count: u8::try_from(count).ok()?,
            types,
            default_item,
            patterns,
        });
        Some(())
    }
}

fn project(lua: &Lua, lines: &[Line]) -> mlua::Result<Table> {
    let rows = lua.create_table_with_capacity(lines.len(), 0)?;
    for (i, line) in lines.iter().enumerate() {
        let row = lua.create_table()?;
        row.raw_set("text", line.text.as_str())?;
        row.raw_set("input", line.input)?;
        row.raw_set("count", line.count)?;
        row.raw_set("nestedInput", line.consume.as_deref())?;
        if !line.input {
            row.raw_set("fallback", line.default_item.as_deref())?;
            let patterns = lua.create_table_with_capacity(line.patterns.len(), 0)?;
            for (index, (result, inputs)) in line.patterns.iter().enumerate() {
                let entry = lua.create_sequence_from(inputs.iter().map(String::as_str))?;
                entry.raw_set("result", result.as_str())?;
                patterns.raw_set(index + 1, entry)?;
            }
            row.raw_set("patterns", patterns)?;
        }
        row.raw_set(
            "types",
            lua.create_sequence_from(line.types.iter().map(String::as_str))?,
        )?;
        if line.input {
            let has = |s: &str| line.text.split_ascii_whitespace().any(|token| token == s);
            row.raw_set("keep", has("mode:keep"))?;
            row.raw_set("destroy", has("mode:destroy"))?;
            row.raw_set(
                "tagged",
                line.text
                    .split_ascii_whitespace()
                    .any(|s| s.starts_with("tags[")),
            )?;
        }
        rows.raw_set(i + 1, row)?;
    }
    Ok(rows)
}

#[derive(Default)]
struct ItemUsage {
    inputs: Vec<String>,
    building: bool,
    product: bool,
}

impl Definitions {
    pub(in crate::server) fn item_usage(&self, lua: &Lua) -> mlua::Result<Function> {
        // Do not expand every possible ingredient into a Lua object at boot.
        let mut index = BTreeMap::<String, ItemUsage>::new();
        let mut ordered = self.recipes.names.iter().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|(_, id)| **id);
        let crafts = ordered.into_iter().filter_map(|(name, &id)| {
            Some((name, self.recipes.recipe(id)?, false))
        });
        let builds = self.recipes.entities.iter().map(|(name, r)| (name, r, true));
        for (name, recipe, building) in crafts.chain(builds) {
            let key = name.strip_prefix("Base.").unwrap_or(name);
            for line in recipe.lines.iter() {
                for full in &line.types {
                    let usage = index.entry(full.clone()).or_default();
                    if line.input {
                        usage.inputs.push(key.to_owned());
                        usage.building |= building;
                    } else {
                        usage.product = true;
                    }
                }
            }
        }
        lua.create_function(move |lua, name: String| {
            if let Some(hit) = index.get(&name) {
                let entries = lua.create_sequence_from(hit.inputs.iter().map(String::as_str))?;
                return Ok((Some(entries), hit.building, hit.product));
            }
            Ok((None, false, false))
        })
    }
}

pub(super) fn loader(lua: &Lua, catalog: &Catalog) -> mlua::Result<Function> {
    // VM creation must not materialize every choice of every plan.
    let lines: Vec<_> = catalog
        .entries
        .iter()
        .chain(catalog.entities.iter().map(|(_, r)| r))
        .map(|r| r.lines.clone())
        .collect();
    let read = lua.create_function(move |lua, index: usize| {
        let line = index
            .checked_sub(1)
            .and_then(|i| lines.get(i))
            .ok_or_else(|| mlua::Error::runtime("invalid recipe line owner"))?;
        project(lua, line)
    })?;
    lua.load(LINES)
        .set_mode(ChunkMode::Text)
        .call::<Function>((read,recipe_output_defaults(lua)?))
}

fn recipe_output_defaults(lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
    let methods = lua.create_table()?;
    methods.raw_set("containsItem", lua.create_function(|_, _: mlua::Table| Ok(crate::native_methods::migrated_253b5bcfbcb6ae139386()))?)?;
    methods.raw_set("isReplaceInput", lua.create_function(|_, _: mlua::Table| Ok(crate::native_methods::migrated_12e451bfd1643f280838()))?)?;
    Ok(methods)
}

const LINES: &str = r#"
local read,defaults=...
return function(recipe,list,recipes,api)
    local manager=getScriptManager()
    local ord,cache={},setmetatable({},{__mode='k'})
    for i,r in ipairs(recipes) do ord[r]=i end
    local detached=setmetatable({},{__mode='k'})
    function api.recipeViewLines(recipe,rows)
        assert(not ord[recipe],'cannot replace catalogue lines')
        if api.forgetRecipeUses then api.forgetRecipeUses(recipe) end
        local previous=cache[recipe]
        if previous then
            for _,value in pairs(previous.mappers) do value:clear() end
        end
        if api.invalidateCraftTags then api.invalidateCraftTags() end
        detached[recipe],cache[recipe]=rows,nil
    end
    function api.supportsWholeRecipeInputs(recipe,wholeOutputs,nested)
        local rows=detached[recipe]
        if not rows then return true end
        for _,row in ipairs(rows) do
            if row.internal then
                if not nested or row.scaled or row.count<0 or row.maximum~=row.count then return false end
            elseif row.input and (row.anyItem or row.scaled or row.resource and row.resource~=ResourceType.Item
                or row.count<1 or row.count%1~=0 or row.maximum~=row.count) then return false end
            if wholeOutputs and not row.internal and not row.input and (row.resource and row.resource~=ResourceType.Item
                or row.count<1 or row.count%1~=0 or row.maximum~=row.count or not nested and row.chance and row.chance~=1) then return false end
        end
        return true
    end
    local input,output={},{}
    local imt,omt={__index=input,__metatable=false},{__index=output,__metatable=false}
    local mapper={}
    local mmt={__index=mapper,__metatable=false}
    function mapper:clear()
        self.inputs,self.entries,self.patterns,self.types,self.default={},{},{},{},nil
    end
    local function makeMapper(name)
        local value=setmetatable({name=name},mmt)
        value:clear()
        return value
    end
    function mapper:getItem(fullType,recipeName)
        assert(type(fullType)=='string' and fullType:find('%S'),'invalid mapper item name')
        local definition=assert(manager:FindItem(fullType,false),'unavailable mapped item '..fullType)
        local recipe=recipeName and manager:getCraftRecipe(recipeName)
        if recipe then
            local category=(recipe:getCategory() or ''):lower()
            if category~='packing' and category~='ammunition' and definition.setIsCraftRecipeProduct then
                definition:setIsCraftRecipeProduct()
            end
            if recipe:canBeResearched() and definition.addResearchableRecipe then
                definition:addResearchableRecipe(recipe)
            end
        end
        return definition
    end
    function mapper:getResultItems() return list(self.types) end
    function mapper:getEntrees() return list(self.entries) end
    function mapper:getPatternForResult(item) return list(self.patterns[item] or {}) end
    function mapper:registerInputScript(line) self.inputs[#self.inputs+1]=line end
    function mapper:isEmpty() return not self.default and #self.entries==0 end
    local function match(row,pattern,data,manual)
        local claimed={}
        for _,want in ipairs(pattern) do
            local found=false
            for _,line in ipairs(row.inputs) do
                if not claimed[line] then
local bound=data:getDataForInputScript(line)
if bound then
    local item
    if manual then item=bound:getFirstInputItem() else item=bound:getMostRecentItem() end
    if item and item:getScriptItem()==want then
        claimed[line],found=true,true
        break
    end
end
                end
            end
            if not found then return false end
        end
        return #pattern>0
    end
    function mapper:getOutputItem(data,manual)
        if data then
            for _,entry in ipairs(self.entries) do
                if match(self,entry.pattern,data,manual) then return entry.result end
            end
        end
        if manual then
            for _,line in ipairs(self.inputs) do
                if not data or not data:getFirstManualInputFor(line) then return nil end
            end
        end
        return self.default
    end
    local function ensure(mappers,key)
        if not mappers[key] then mappers[key]=makeMapper(key) end
        return mappers[key]
    end
    local function bindMapper(row,mappers,types)
        local key=row.text:match('mapper:([^%s]+)')
        local m=key and ensure(mappers,key) or makeMapper()
        m.types=types
        local function resolve(name,isProduct)
            -- Signed catalogs can be partial. A private script must resolve
            -- all its declared entries before exposing a result.
            if not detached[row.parent] and not manager:FindItem(name,false) then return end
            local owner=isProduct and row.parent:getName() or nil
            return m:getItem(name,owner)
        end
        if row.fallback then m.default=resolve(row.fallback,true) end
        for _,entry in ipairs(row.patterns) do
            local result=resolve(entry.result,true)
            local pattern={}
            for _,name in ipairs(entry) do
                local item=resolve(name,false)
                if item then pattern[#pattern+1]=item end
            end
            if result and #pattern==#entry then
                m.entries[#m.entries+1]={pattern=pattern,result=result}
                m.patterns[result]=pattern
            end
        end
        row.mapper=m
    end
    local function loadLines(parent)
        local prior=cache[parent]
        if prior then return prior end
        local rows=detached[parent] or read(assert(ord[parent]))
        for i=#rows,1,-1 do
            local row=rows[i]
            if row.nestedInput then
                local child=api.signedRecipeChild(row.nestedInput,row)
                row.consumeFromItem=child
                table.insert(rows,i+1,child)
            end
        end
        local ins,outs,mappers={},{},{}
        for n,row in ipairs(rows) do
            row.parent,row.index=parent,n-1
            row.flags,row.shaped={},-1
            row.resource,row.match=row.resource or ResourceType.Item,row.match or FluidMatchMode.Exact
            row.mode=row.keep and ItemApplyMode.Keep or row.destroy and ItemApplyMode.Destroy or ItemApplyMode.Normal
            local flags=row.input and InputFlag or OutputFlag
            for word in row.text:gmatch('%S+') do
                local names=word:match('^flags%[(.+)%]$')
                if names then
for key in names:gmatch('[^;]+') do row.flags[assert(flags[key])]=true end
                end
                local index=word:match('^shapedIndex:(.+)$')
                if index then row.shaped=assert(tonumber(index)) end
            end
            local types={}
            for _,key in ipairs(row.types) do
                local definition=manager:FindItem(key,false)
                if definition then types[#types+1]=definition end
            end
            if row.anyItem then
                local all=manager:getAllItems()
                local function needs(kind,flag)
return row.flags[flag] or row.consumeFromItem and row.consumeFromItem.resource==kind
    or row.createToItem and row.createToItem.resource==kind
                end
                local fluid=needs(ResourceType.Fluid,InputFlag.ItemIsFluid)
                local energy=needs(ResourceType.Energy,InputFlag.ItemIsEnergy)
                for i=0,all:size()-1 do
local v=all:get(i)
if fluid and v:containsComponent(ComponentType.FluidContainer)
    or not fluid and (not energy or v:isItemType(ItemType.DRAINABLE)) then types[#types+1]=v end
                end
            end
            row.possible=list(types)
            if row.input then
                setmetatable(row,imt)
                if not row.internal then ins[#ins+1]=row end
                local key=row.text:match('mappers%[([^%]]+)%]')
                if key then
for name in key:gmatch('[^;]+') do ensure(mappers,name):registerInputScript(row) end
                end
                if row.flags[InputFlag.Prop1] then parent.prop1=row end
                if row.flags[InputFlag.Prop2] then parent.prop2=row end
                if row.flags[InputFlag.ToolLeft] then parent.toolLeft=row end
                if row.flags[InputFlag.ToolRight] then parent.toolRight=row end
            else
                setmetatable(row,omt)
                if not row.internal then outs[#outs+1]=row end
                if not row.internal and row.resource==ResourceType.Item then bindMapper(row,mappers,types) end
            end
        end
        local result={all=list(rows),inputs=list(ins),outputs=list(outs),rows=rows,mappers=mappers}
        cache[parent]=result
        return result
    end
    function recipe:getInputs() return loadLines(self).inputs end
    function recipe:getOutputMapper(key) return loadLines(self).mappers[key] end
    function recipe:getOrCreateOutputMapper(key) return ensure(loadLines(self).mappers,key) end
    function recipe:getOutputs() return loadLines(self).outputs end
    function recipe:getToolLeft() loadLines(self) return self.toolLeft end
    function recipe:getToolRight() loadLines(self) return self.toolRight end
    function recipe:isUsesTools() return self:getToolLeft()~=nil or self:getToolRight()~=nil end
    function recipe:getProp1() loadLines(self) return self.prop1 end
    function recipe:getProp2() loadLines(self) return self.prop2 end
    function recipe:setProp1(line) loadLines(self) self.prop1=line end
    function recipe:setProp2(line) loadLines(self) self.prop2=line end
    local function anyLine(lines,fn,key)
        for i=0,lines:size()-1 do if fn(lines:get(i),key) then return true end end
        return false
    end
    function recipe:canUseItem(key) return anyLine(self:getInputs(),input.canUseItem,key) end
    function recipe:hasOnTickInputs() return anyLine(self:getInputs(),input.isApplyOnTick) end
    function recipe:hasOnTickOutputs() return anyLine(self:getOutputs(),output.isApplyOnTick) end
    function recipe:getIoLines() return loadLines(self).all end
    function recipe:getIndexForIO(line)
        for i,entry in ipairs(loadLines(self).rows) do
            if entry==line then return i-1 end
        end
        return -1
    end
    function recipe:containsIO(line) return self:getIndexForIO(line)>=0 end
    function recipe:getIOForIndex(index) return loadLines(self).rows[index+1] end
    function recipe:canOutputItem(item)
        local results=loadLines(self).outputs
        for index=0,results:size()-1 do
            if results:get(index):canOutputItem(item) then return true end
        end
        return false
    end
    local function amount(line,key,maximum)
        local fallback=maximum and line.maximum or line.count
        local counts=maximum and line.maxima or line.amounts
        if type(key)=='number' then
            if key<0 or key%1~=0 then error('invalid input index') end
            return counts and counts[key+1] or fallback
        end
        if line.input and type(key)=='string' then
            local full=string.find(key,'.',1,true) and key or 'Base.'..key
            for i,name in ipairs(line.types) do
                if string.lower(name)==string.lower(full) then return counts and counts[i] or fallback end
            end
            return 1
        end
        return fallback
    end
    for _,methods in ipairs({input,output}) do
        function methods:getOriginalLine() return self.text end
        function methods:getParentRecipe() return self.parent end
        function methods:getRecipeLineIndex() return self.parent:getIndexForIO(self) end
        function methods:hasFlag(flag) return self.flags[flag]==true end
        function methods:getShapedIndex() return self.shaped end
        function methods:getResourceType() return self.resource end
        function methods:getItemApplyMode() return self.mode end
        function methods:isApplyOnTick() return self.applyOnTick==true end
        function methods:getFluidMatchMode() return self.match end
        function methods:isFluidExact()
            return self.resource==ResourceType.Fluid and self.match==FluidMatchMode.Exact
        end
        function methods:isFluidPrimary()
            return (self.input or self.resource==ResourceType.Fluid) and self.match==FluidMatchMode.Primary
        end
        function methods:isFluidAnything()
            return (self.input or self.resource==ResourceType.Fluid) and self.match==FluidMatchMode.Anything
        end
        function methods:hasCreateToItem() return self.createToItem~=nil end
        function methods:getCreateToItemScript() return self.createToItem end
        function methods:getAmount(key) return amount(self,key,false) end
        function methods:getIntAmount(key) return math.floor(amount(self,key)) end
        function methods:getMaxAmount(key) return amount(self,key,true) end
        function methods:getIntMaxAmount(key) return math.floor(self:getMaxAmount(key)) end
        function methods:isVariableAmount() return self:getAmount()~=self:getMaxAmount() end
    end
    local function bindFlags(methods,enum,predicates)
        for name,key in pairs(predicates) do
            local flag=assert(enum[key])
            methods[name]=function(self) return self:hasFlag(flag) end
        end
    end
    bindFlags(input,InputFlag,{
        allowDestroyedItem='AllowDestroyedItem',
        allowFrozenItem='AllowFrozenItem',
        allowRottenItem='AllowRottenItem',
        dontPutBack='DontPutBack',
        inheritColor='InheritColor',
        inheritCondition='InheritCondition',
        inheritHeadCondition='InheritHeadCondition',
        inheritSharpness='InheritSharpness',
        inheritUses='InheritUses',
        isAutomationOnly='AutomationOnly',
        isCookedFoodItem='IsCookedFoodItem',
        isDamaged='IsDamaged',
        isEmpty='IsEmpty',
        isEmptyContainer='IsEmptyContainer',
        isExclusive='IsExclusive',
        isFull='IsFull',
        isHandcraftOnly='HandcraftOnly',
        isHeadPart='IsHeadPart',
        isItemCount='ItemCount',
        isNotDull='IsNotDull',
        isNotWorn='IsNotWorn',
        isProp1='Prop1',
        isProp2='Prop2',
        isSharpenable='IsSharpenable',
        isToolLeft='ToolLeft',
        isToolRight='ToolRight',
        isUncookedFoodItem='IsUncookedFoodItem',
        isUndamaged='IsUndamaged',
        isWholeFoodItem='IsWholeFoodItem',
        isWorn='IsWorn',
        mayDegrade='MayDegrade',
        mayDegradeHeavy='MayDegradeHeavy',
        mayDegradeLight='MayDegradeLight',
        mayDegradeVeryLight='MayDegradeVeryLight',
        notEmpty='NotEmpty',
        notFull='NotFull',
        sharpnessCheck='SharpnessCheck',
    })
    bindFlags(output,OutputFlag,{
        isAutomationOnly='AutomationOnly',
        isHandcraftOnly='HandcraftOnly',
    })
    function input:isReplace() return false end
    function input:getReplaceOutputScript() return nil end
    function input:isKeep() return self.mode==ItemApplyMode.Keep end
    function input:isDestroy() return self.mode==ItemApplyMode.Destroy end
    function input:isFluidMixture() return self.match==FluidMatchMode.Mixture end
    function input:hasConsumeFromItem() return self.consumeFromItem~=nil end
    function input:getConsumeFromItemScript() return self.consumeFromItem end
    function input:hasParentScript() return self.parentLine~=nil end
    function input:getParentScript() return self.parentLine end
    function input:isAcceptsAnyItem() return self.anyItem==true end
    function input:isAcceptsAnyFluid() return self.anyFluid==true end
    function input:isAcceptsAnyEnergy() return self.anyEnergy==true end
    function input:typeCheck(t) return self.resource==t end
    function input:isValid()
        if self.resource==ResourceType.Item then return self:isAcceptsAnyItem() or #self.types>0 end
        if self.resource==ResourceType.Fluid then return self:isAcceptsAnyFluid() or self.filter and self.filter:isSealed() or false end
        return self.resource==ResourceType.Energy and (self:isAcceptsAnyEnergy() or self.energies and not self.energies:isEmpty() or false)
    end
    function input:getPossibleInputFluids()
        if self.anyFluid then return Fluid.getAllFluids() end
        if not self.fluids then self.fluids=ArrayList.new() end
        return self.fluids
    end
    function input:getPossibleInputEnergies()
        if self.anyEnergy then return Energy.getAllEnergies() end
        if not self.energies then self.energies=ArrayList.new() end
        return self.energies
    end
    local function inputFilter(self,tooltip)
        if self.anyFluid then return getText and getText('Fluid_Name_Any') or 'Fluid_Name_Any' end
        local filter=self.filter or FluidFilter.new()
        if tooltip then return filter:getFilterTooltipText() end
        return filter:getFilterDisplayName()
    end
    function input:getInputFluidFilterDisplayName() return inputFilter(self,false) end
    function input:getInputFluidFilterTooltip() return inputFilter(self,true) end
    function input:containsFluid(f)
        return f~=nil and (self.anyFluid==true or self.filter~=nil and self.filter:allows(f))
    end
    function input:containsEnergy(e)
        return e~=nil and (self.anyEnergy==true or self.energies~=nil and self.energies:contains(e))
    end
    function input:isEnergyMatch(e)
        if self.resource~=ResourceType.Energy or not e then return false end
        if e.isEnergy then return e:isEnergy() and self:containsEnergy(e:getEnergy()) end
        return self:containsEnergy(e)
    end
    function input:isFluidMatch(c)
        if self.resource~=ResourceType.Fluid or not c or c:isEmpty() then return false end
        if self:isFluidExact() then return not c:isMixture() and self:containsFluid(c:getPrimaryFluid()) end
        if self:isFluidPrimary() then return self:containsFluid(c:getPrimaryFluid()) end
        if self:isFluidMixture() then
            local sample=c:createFluidSample()
            local accepted=true
            for i=0,sample:size()-1 do
                if not self:containsFluid(sample:getFluid(i)) then accepted=false break end
            end
            sample:release()
            return accepted
        end
        return true
    end
    function input:isTool() return self:isToolLeft() or self:isToolRight() end
    function input:getItemTags()
        if not self.tagSet then
            self.tagSet=HashSet.new()
            local tags=not self.anyItem and self.text:match('tags%[(.-)%]')
            if tags then
                for name in tags:gmatch('[^;]+') do self.tagSet:add(ItemTag.get(name) or name) end
            end
        end
        return self.tagSet
    end
    function input:getRelativeScale(key)
        local base,n=self:getAmount(),self:getAmount(key)
        return base~=0 and n~=0 and n/base or 1
    end
    function input:isCanBeDoneFromFloor()
        return self:hasFlag(InputFlag.CanBeDoneFromFloor) or self.parent:isCanBeDoneFromFloor()
    end
    function input:isRecordInput()
        if self:hasFlag(InputFlag.RecordInput) then return true end
        return not self:isKeep() and not self:hasFlag(InputFlag.DontRecordInput) and self.parent:isBuildableRecipe()
    end
    function input:isUsesPartialItem(item)
        if not item or self:isItemCount() or self:isDestroy() or self:isKeep() then return false end
        if item:isItemType(ItemType.DRAINABLE) then return item:getUseDelta()<1 end
        return item:isItemType(ItemType.FOOD) and math.abs(item:getHungerChange())>1
    end
    function input:hasPossibleFrozenFoodInputItems()
        for i=0,self.possible:size()-1 do
            local item=self.possible:get(i)
            if item:isItemType(ItemType.FOOD) and not item:isCantBeFrozen() then return true end
        end
        return false
    end
    function input:dontAllowFrozenItem()
        return self.resource==ResourceType.Item and self:hasPossibleFrozenFoodInputItems() and not self:allowFrozenItem()
    end
    function input:allowFavorites() return self:isKeep() or self:hasFlag(InputFlag.AllowFavorite) end
    function input:passesFavoriteTest(v) return not v:isFavorite() or self:allowFavorites() end
    function input:passesRottenTest(v) return not v:isFood() or not v:isRotten() or self:allowRottenItem() end
    function input:passesFrozenTest(v) return not v:isFood() or not v:isFrozen() or self:allowFrozenItem() end
    function input:passesBrokenTest(v) return not v:isBroken() or self:allowDestroyedItem() end
    function input:passesSealedTest(v)
        local yes=self:hasFlag(InputFlag.IsSealed)
        if not yes and not self:hasFlag(InputFlag.IsNotSealed) then return true end
        local text=v:getName()
        local key=getText and getText('Fluid_Sealed') or 'Fluid_Sealed'
        return text~=nil and (text:find(key,1,true)~=nil)==yes
    end
    function input:doesItemPassRoutineStatusTests(v,chr)
        if chr and chr.getPlayerCraftHistory and v.isNoRecipes and v:isNoRecipes(chr) then return false end
        return self:passesFavoriteTest(v) and self:passesRottenTest(v) and self:passesFrozenTest(v)
            and self:passesBrokenTest(v) and self:passesSealedTest(v)
    end
    function input:doesItemPassClothingTypeStatusTests(v)
        local bag=v:getContainer()
        local parent=bag and bag:getParent()
        if api.craftBody and api.craftBody(parent) then return true end
        if self:isWorn() and not v:isWorn() then return false end
        return not self:isNotWorn() or not v:isWorn() and not v:isEquipped()
    end
    function input:doesItemPassDamageStatusTests(v)
        if self:isDamaged() and not v:isDamaged() then return false end
        return not self:isUndamaged() or not v:isDamaged()
    end
    function input:doesItemPassFoodAndCookingTests(v)
        if not v:isFood() then return true end
        if self:isWholeFoodItem() and not v:isWholeFoodItem() then return false end
        if not v:isCookable() then return true end
        return (not self:isUncookedFoodItem() or v:isUncooked()) and (not self:isCookedFoodItem() or not v:isUncooked())
    end
    local function fillsLine(line,full,empty)
        return (not line:isFull() or full) and (not line:isEmpty() or empty)
            and (not line:notFull() or not full) and (not line:notEmpty() or not empty)
    end
    function input:doesItemPassIsOrNotEmptyAndFullTests(v)
        if v:IsInventoryContainer() and self:isEmpty() and not v:isEmpty() then return false end
        if v:IsDrainable() and not fillsLine(self,v:isFullUses(),v:isEmptyUses()) then return false end
        local radio=v.getDeviceData and v:getDeviceData()
        if radio and radio:getIsBatteryPowered() and not fillsLine(self,radio:getPower()==1,not radio:getHasBattery()) then return false end
        local liquid=v:getFluidContainer()
        if liquid and (self:isFull() and not liquid:isFull() or self:isEmpty() and not liquid:isEmpty()) then return false end
        if self:hasFlag(InputFlag.ItemIsEnergy) and (not v:IsDrainable() or not v.isEnergy or not v:isEnergy()) then return false end
        return true
    end
    local function acceptsContent(parent,v)
        local line=parent:getConsumeFromItemScript()
        if not line then return true end
        if line.resource==ResourceType.Fluid then
            local fc=v:getFluidContainer()
            return line:isFluidMatch(fc) and (not line:isFull() or fc:isFull())
                and (not parent:isItemCount() or fc:getAmount()>=line:getAmount())
                and math.min(line:getAmount(),fc:getAmount())>=0.00001
        end
        if not v:IsDrainable() or v:getCurrentUses()<line:getIntAmount() then return false end
        if line.resource==ResourceType.Energy then return line:isEnergyMatch(v) end
        return line:containsItem(v:getScriptItem()) and (not line:isFull() or v:isFullUses())
    end
    local function acceptsAddition(parent,v)
        local line=parent:getCreateToItemScript()
        if not line then return true end
        local n,stored,limit=line:getAmount()
        if line.resource==ResourceType.Fluid then
            local c=v:getFluidContainer()
            if not c or c:isFull() or not c:canAddFluid(line:getFluid()) then return false end
            stored,limit=c:getAmount(),c:getCapacity()
        else
            if not v:IsDrainable() or line.resource==ResourceType.Energy and not line:isEnergyMatch(v) then return false end
            n,stored,limit=n>0 and line:getIntAmount() or 1,v:getCurrentUses(),v:getMaxUses()
        end
        if line:hasFlag(OutputFlag.ForceEmpty) then stored=0 end
        if stored>0 and line:hasFlag(OutputFlag.IsEmpty) then return false end
        local amount=line:hasFlag(OutputFlag.AlwaysFill) and limit-stored or math.min(n,limit-stored)
        return amount>0 and (not line:hasFlag(OutputFlag.RespectCapacity) or amount>=n)
    end
    function input:canUseItem(key,chr)
        if self.resource~=ResourceType.Item then return false end
        if type(key)=='string' then
            for i=0,self.possible:size()-1 do
                local script=self.possible:get(i)
                if script:getName()==key or script:getFullName()==key then return true end
            end
            return false
        end
        if not key or not key.getScriptItem or not self:containsItem(key:getScriptItem()) then return false end
        if api.previewSpent and api.previewSpent(key) then return false end
        if not self.parent:OnTestItem(key,chr) then return false end
        if not self:doesItemPassRoutineStatusTests(key,chr) or not self:doesItemPassClothingTypeStatusTests(key)
            or not self:doesItemPassDamageStatusTests(key) or not self:doesItemPassIsOrNotEmptyAndFullTests(key)
            or not self:doesItemPassFoodAndCookingTests(key) then return false end
        if self:isEmptyContainer() and key:IsInventoryContainer() and not key:isEmpty() then return false end
        return acceptsContent(self,key) and acceptsAddition(self,key)
    end
    function input:getPossibleInputItems() return self.possible end
    function input:getItems() return list(self.types) end
    function input:containsItem(script) return self.possible:contains(script) end
    output.containsItem=defaults.containsItem
    output.isReplaceInput=defaults.isReplaceInput
    function output:getChance() return self.chance or 1 end
    function output:isCreateUses() return self.resource==ResourceType.Item end
    function output:getOutputMapper() return self.mapper end
    function output:getItem(data) if self.mapper then return self.mapper:getOutputItem(data) end end
    function output:getPossibleResultItems()
        if self.mapper then return self.mapper:getResultItems() end
        return self.possible
    end
    function output:typeCheck(t) return self.resource==t end
    function output:getFluid() return self.fluid end
    function output:getEnergy() return self.energy end
    function output:isValid()
        if self:typeCheck(ResourceType.Item) then return self:getPossibleResultItems():size()>0 end
        if self:typeCheck(ResourceType.Fluid) then return self.fluid~=nil end
        return self:typeCheck(ResourceType.Energy) and self.energy~=nil
    end
    local function singleOutput(row,key,token)
        local result=row[key]
        if not result then result=ArrayList.new() row[key]=result end
        if token and result:isEmpty() then result:add(token) end
        return result
    end
    function output:getPossibleResultFluids() return singleOutput(self,'resultFluids',self.fluid) end
    function output:getPossibleResultEnergies() return singleOutput(self,'resultEnergies',self.energy) end
    function output:containsEnergy(e) return self:typeCheck(ResourceType.Energy) and e~=nil and e==self.energy end
    function output:containsFluid(f) return self:typeCheck(ResourceType.Fluid) and f~=nil and f==self.fluid end
    function output:isEnergyMatch(v)
        if not v or not self:typeCheck(ResourceType.Energy) then return false end
        if v.isEnergy then return v:isEnergy() and self:containsEnergy(v:getEnergy()) end
        return self:containsEnergy(v)
    end
    function output:isFluidMatch(c)
        if not self:typeCheck(ResourceType.Fluid) or not c then return false end
        if c:isEmpty() then return true end
        if self:isFluidExact() then return not c:isMixture() and self:containsFluid(c:getPrimaryFluid()) end
        return not self:isFluidPrimary() or self:containsFluid(c:getPrimaryFluid())
    end
    function output:canOutputItem(value)
        if not value then return false end
        if value.getScriptItem then value=value:getScriptItem() end
        return self.possible:contains(value)
    end
    local function resolveNested(row)
        if not row.createToItem and not row.consumeFromItem then return end
        assert(row:getResourceType()==ResourceType.Item and row:getIntAmount()==1
            and not row:isVariableAmount() and not row:isApplyOnTick(),'invalid nested resource parent')
        if row.createToItem then row.createToItem:OnPostWorldDictionaryInit() end
        if row.consumeFromItem then row.consumeFromItem:OnPostWorldDictionaryInit() end
        if not row.input then row.mode=ItemApplyMode.Normal
        elseif row.createToItem or not row:isDestroy() then row.mode=ItemApplyMode.Keep end
    end
    function input:OnPostWorldDictionaryInit()
        resolveNested(self)
        if self.resource~=ResourceType.Item then
            api.refreshRecipeResources(self)
        elseif not self.anyItem then
            for i=0,self.possible:size()-1 do
                api.recordRecipeUse(self.parent,self.possible:get(i))
            end
        end
    end
    function output:OnPostWorldDictionaryInit()
        resolveNested(self)
        if self.resource~=ResourceType.Item then
            api.refreshRecipeResources(self)
        elseif not self.internal then
            assert(self.mapper,'missing output mapper')
            for i=0,self.possible:size()-1 do
                local item=self.possible:get(i)
                local category=(self.parent:getCategory() or ''):lower()
                if category~='packing' and category~='ammunition' then item:setIsCraftRecipeProduct() end
                if self.parent:canBeResearched() then item:addResearchableRecipe(self.parent) end
            end
        end
        assert(self.internal and self.resource==ResourceType.Item or self:isValid(),'invalid recipe output')
    end
end
"#;
