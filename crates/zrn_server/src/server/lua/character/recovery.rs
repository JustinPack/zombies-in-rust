//! BodyDamage recovery values share the server's active simulation rates.
use super::*;

const METHODS: &str = r#"
local playerById,damage,raise,relief=...
local clock,panic=getGameTime(),CharacterStat.PANIC
local check,floor,ceil=assert,math.floor,math.ceil
local function read(index)
    return function(self) return self.recovery[index] end
end
damage.getStandardHealthAddition=read(1)
damage.getReducedHealthAddition=read(2)
damage.getSeverlyReducedHealthAddition=read(3)
damage.getSleepingHealthAddition=read(4)
damage.getHealthReductionFromSevereBadMoodles=read(5)
damage.getInfectionGrowthRate=read(6)
damage.getPanicIncreaseValue=read(7)
damage.getPanicReductionValue=read(8)
damage.getPanicIncreaseValueFrame=read(9)
damage.getBoredomDecreaseFromReading=read(10)
damage.getGeneralWoundInfectionLevel=read(11)
damage.getInitialThumpPain=read(12)
damage.getInitialScratchPain=read(13)
damage.getInitialBitePain=read(14)
damage.getInitialWoundPain=read(15)
damage.getContinualPainIncrease=read(16)
damage.getPainReductionFromMeds=read(17)
damage.getStandardPainReductionWhenWell=read(18)
damage.getDrunkIncreaseValue=read(19)
damage.getDrunkReductionValue=read(20)
local function alarm(self,n,rate)
    local player=self.parent
    local stats=player:getStats()
    if player:hasTrait(CharacterTrait.DESENSITIZED) then
        stats:reset(panic)
    else
        stats:add(panic,raise(rate,n,player:getBetaEffect(),player:getBetaDelta(),
            player:hasTrait(CharacterTrait.COWARDLY),player:hasTrait(CharacterTrait.BRAVE)))
    end
end
function damage:IncreasePanicFloat(delta)
    alarm(self,delta,self:getPanicIncreaseValueFrame())
end
function damage:IncreasePanic(count)
    check(count%1==0,'invalid sight count')
    if self.parent.senses and self.parent.senses.vehicle then
        count=count<0 and ceil(count/2) or floor(count/2)
    end
    alarm(self,count,self:getPanicIncreaseValue())
end
function damage:ReducePanic()
    local player=self.parent
    local stats=player:getStats()
    if not stats:isAtMinimum(panic) then
        stats:remove(panic,relief(self:getPanicReductionValue(),clock:getThirtyFPSMultiplier(),
            player:getHoursSurvived(),player:isAsleep()))
    end
end
function damage:UpdatePanicState()
    local player=self.parent
    local stats=player:getStats()
    local seen=stats:getNumVisibleZombies()
    local difference=seen-self:getOldNumZombiesVisible()
    self:setOldNumZombiesVisible(seen)
    if player:hasTrait(CharacterTrait.DESENSITIZED) then stats:reset(panic)
    elseif difference>0 then self:IncreasePanic(difference)
    else self:ReducePanic() end
end
return function(id,values)
    local view=playerById(id):getBodyDamage()
    view.recovery=values
end
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let damage = api.raw_get::<Table>("damageMethods")?;
    let raise = lua.create_function(|_, (base, n, effect, delta, afraid, brave): (f32, f32, f32, f32, bool, bool)| {
        Ok(survival::Simulation::panic_gain(base, n, effect, delta, afraid, brave))
    })?;
    let relief = lua.create_function(|_, (base, ticks, hours, asleep): (f32, f32, f64, bool)| {
        Ok(survival::Simulation::panic_decay(base, ticks, hours, asleep))
    })?;
    let attach = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((player, damage, raise, relief))?;
    api.raw_set("recoveryView", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
    body: &[u8],
) -> mlua::Result<()> {
    let fields = survival.recovery_view(id.owner, body).ok_or_else(bad)?;
    let values = engine.lua.create_sequence_from(fields)?;
    engine
        .api
        .raw_get::<Function>("recoveryView")?
        .call::<()>((id.online(), values))
}
