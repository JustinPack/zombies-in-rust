//! Script views of observed passengers and parked parts. Keep the original
//! part ordinals even when the corresponding cargo cannot be projected.
use super::{ChunkMode, Lua, Table};

// Values and references are local to one script call. No parked vehicle,
// passenger snapshot or authoritative controller is mutated by these methods.
fn install_cabin_routes(lua: &Lua, methods: &Table) -> mlua::Result<()> {
    use mlua::ObjectLike;
    // All handles are local to one invocation. Keep the selected records
    // alive through the complete call, even when a script changes the seat.
    #[derive(Clone,Copy,PartialEq,Eq)]
    enum Ref { Car, Actor, Seat, Players, Other, Tow, Alarm, Text, Animation, Sound, Emitter, Part, Parts }
    use Ref::*;
    fn missing() -> mlua::Error { mlua::Error::runtime("invalid cabin projection") }
    fn view(slot: &Option<Table>) -> mlua::Result<&Table> { slot.as_ref().ok_or_else(missing) }
    fn find_seat(s: &mut (Table,Option<Table>), _: Option<Ref>, _: Option<Ref>) -> mlua::Result<i32> {
        s.0.call_method("getSeat",s.1.clone())
    }
    fn show(car: Table, seat: i32) -> mlua::Result<bool> {
        crate::native_methods::migrated_ac385e9a23f0e9844eb9(&mut (car,None::<Table>), Car, seat, |s,_,index| {
            s.1 = s.0.call_method::<Option<Table>>("getScriptPassenger",index)?;
            Ok(s.1.as_ref().map(|_| Seat))
        }, |s,_| view(&s.1)?.raw_get::<bool>("showPassenger"))
    }
    methods.raw_set("showSeat", lua.create_function(|_,(car,seat): (Table,i32)| show(car,seat))?)?;
    methods.raw_set("showActor", lua.create_function(|_,(car,actor): (Table,Option<Table>)| {
        let who=actor.as_ref().map(|_| Actor);
        crate::native_methods::migrated_60202771b0dbb8c69733(&mut (car,actor), Car, who, find_seat,
            |s,_,index| show(s.0.clone(),index))
    })?)?;
    methods.raw_set("crawler", lua.create_function(|_,(car,actor): (Table,Option<Table>)| {
        let who=actor.as_ref().map(|_| Actor);
        crate::native_methods::migrated_53b3604171f915612de6(&mut (car,actor), Car, who, find_seat)
    })?)?;
    methods.raw_set("canLight", lua.create_function(|_,(car,actor): (Table,Option<Table>)| {
        let who=actor.as_ref().map(|_| Actor);
        crate::native_methods::migrated_4f6798da69545d492cb9(&mut (car,actor), Car, who,
            |s,_| s.0.call_method::<bool>("hasLighter",()),
            |s,_| s.0.call_method::<f32>("getBatteryCharge",()), find_seat)
    })?)?;
    methods.raw_set("driverMode", lua.create_function(|_,car: Table| {
        crate::native_methods::migrated_7bc0b4d21f89ff12757c(&mut (car,None::<Table>), Car, |s,_| {
            s.1=s.0.call_method::<Option<Table>>("getDriverRegardlessOfTow",())?;
            Ok(s.1.as_ref().map(|_| Actor))
        }, |s,_| view(&s.1)?.call_method::<bool>("isGodMod",()))
    })?)?;
    methods.raw_set("keyboard", lua.create_function(|_,(car,players): (Table,Table)| {
        crate::native_methods::migrated_bd55a4f7bfdeff3826fa(&mut (car,players,None::<Table>), Car, |s,_,index| {
            s.2=s.0.call_method::<Option<Table>>("getCharacter",index)?;
            Ok(s.2.as_ref().map(|_| Actor))
        }, |_| Ok(Some(Players)), |s,_,index| {
            if index!=0 { return Err(missing()); }
            let local=s.1.get::<Option<Table>>(index)?;
            Ok(local.map(|p| if s.2.as_ref()==Some(&p) {Actor} else {Other}))
        }, |s,_| Ok(s.0.call_method::<Option<Table>>("getVehicleTowedBy",())?.map(|_| Tow)))
    })?)?;
    methods.raw_set("repeatScript", lua.create_function(|_,(car,apply): (Table,mlua::Function)| {
        crate::native_methods::migrated_b202141e24eec27dd5d3(&mut (car,apply,None::<mlua::String>), Car,
            |s,_| {
                s.2=s.0.raw_get("script")?;
                Ok(s.2.as_ref().map(|_| Text))
            },
            |s,_,_| s.1.call::<()>((s.0.clone(),s.2.clone())))
    })?)?;
    methods.raw_set("sound", lua.create_function(|_,(car,name): (Table,Option<mlua::String>)| {
        let sound=name.as_ref().map(|_| Sound);
        crate::native_methods::migrated_5624cee22c1f56f0932e(&mut (car,name,None::<Table>), Car, sound, |s,_| {
            s.2=s.0.call_method::<Option<Table>>("getEmitter",())?;
            Ok(s.2.as_ref().map(|_| Emitter))
        }, |s,_,_| view(&s.2)?.call_method::<i64>("playSound",s.1.clone()))
    })?)?;
    methods.raw_set("passengerSound", lua.create_function(|_,(car,index,id): (Table,i32,Option<mlua::String>)| {
        let label=id.as_ref().map(|_| Text);
        crate::native_methods::migrated_097640bf79a17e4b0acd(&mut (car,id,None::<Table>,None::<mlua::String>), Car,index,label,
            |s,_,i,_| {
                s.2=s.0.call_method::<Option<Table>>("getPassengerAnim",(i,s.1.clone()))?;
                Ok(s.2.as_ref().map(|_| Animation))
            }, |s,_| {
                s.3=view(&s.2)?.raw_get("sound")?;
                Ok(s.3.as_ref().map(|_| Sound))
            }, |s,_,_| s.0.call_method::<()>("playSound",s.3.clone()))
    })?)?;
    methods.raw_set("partSound", lua.create_function(|_,(car,part,player,id):
        (Table,Option<Table>,Option<Table>,Option<mlua::String>)| {
        let label=id.as_ref().map(|_| Text);
        let who=player.as_ref().map(|_| Actor);
        let member=part.as_ref().map(|_| Part);
        let mut frame=(car,part,player,id,None::<Table>,None::<Table>,None::<mlua::String>,None::<Table>);
        crate::native_methods::migrated_404350c655b9b6c2398d(&mut frame,Car,member,who,label,
            |s,_| {
                s.4=s.0.raw_get("parts")?;
                Ok(s.4.as_ref().map(|_| Parts))
            },
            |s,_,_| view(&s.4)?.call_method::<bool>("contains",s.1.clone()),
            |s,_,_| {
                s.5=view(&s.1)?.call_method::<Option<Table>>("getAnimById",s.3.clone())?;
                Ok(s.5.as_ref().map(|_| Animation))
            }, |s,_| {
                s.6=view(&s.5)?.raw_get("sound")?;
                Ok(s.6.as_ref().map(|_| Sound))
            }, |s,_| {
                s.7=s.0.call_method::<Option<Table>>("getEmitter",())?;
                Ok(s.7.as_ref().map(|_| Emitter))
            }, |s,_,_,_| view(&s.7)?.call_method::<i64>("playSound",(s.6.clone(),s.2.clone())))
    })?)?;
    methods.raw_set("onAlarmStart",lua.create_function(|_,car: Table| {
        crate::native_methods::migrated_7a11b555b0de0e71732c(&mut (car,None::<Table>),Car,|s,_| {
            s.1=s.0.raw_get("vehicleAlarm")?;
            Ok(s.1.as_ref().map(|_| Alarm))
        },|s,_| view(&s.1)?.call_method::<()>("onAlarmStart",()))
    })?)?;
    methods.raw_set("onAlarmStop",lua.create_function(|_,car: Table| {
        crate::native_methods::migrated_5a618df87ee7bbd863cf(&mut (car,None::<Table>),Car,|s,_| {
            s.1=s.0.raw_get("vehicleAlarm")?;
            Ok(s.1.as_ref().map(|_| Alarm))
        },|s,_| view(&s.1)?.call_method::<()>("onAlarmStop",()))
    })?)?;
    Ok(())
}

fn cabin_views(lua: &Lua) -> mlua::Result<Table> {
    use mlua::ObjectLike;
    #[derive(PartialEq, Eq, Clone, Copy)]
    enum View { Car, Passenger, Gear, Letter, Frame, Origin }
    let methods = lua.create_table()?;
    methods.raw_set("removed", lua.create_function(|_, value: bool| {
        Ok(crate::native_methods::migrated_42b889e4d604c7194aca(&value))
    })?)?;
    methods.raw_set("condition", lua.create_function(|_, ()| {
        Ok(crate::native_methods::migrated_cc9ecb214532ec701e04())
    })?)?;
    methods.raw_set("target", lua.create_function(|_, ()| {
        Ok(crate::native_methods::migrated_fce2574082dd2bb9ecfb::<Table>())
    })?)?;
    methods.raw_set("snap", lua.create_function(|_, mut car: Table| {
        crate::native_methods::migrated_cfe554a63945634e4cac(&mut car, View::Car,
            |v, _| v.call_method::<bool>("isPhysicsActive", ()))
    })?)?;
    methods.raw_set("joypad", lua.create_function(|_, (car, instance): (Table, mlua::Function)| {
        // Keep the exact occupant selected by getCharacter, even if a
        // callback replaces the seat occupant during this read.
        let mut seat = (car, None::<Table>, false);
        crate::native_methods::migrated_8186c073f1d53d3458a5(&mut seat, View::Car,
            |s, _, index| {
                s.1 = s.0.call_method::<Option<Table>>("getCharacter", index)?;
                Ok(s.1.as_ref().map(|_| View::Passenger))
            },
            |s, handle| {
                s.2 = handle == Some(View::Passenger)
                    && instance.call::<bool>((s.1.clone(), "IsoPlayer"))?;
                Ok(s.2)
            },
            |s, handle| {
                if handle.is_none() || handle == Some(View::Passenger) && s.2 { Ok(()) }
                else { Err(mlua::Error::runtime("invalid vehicle passenger cast")) }
            },
            |s, _| s.1.as_ref().ok_or_else(|| mlua::Error::runtime("missing vehicle passenger"))?
                .call_method::<i32>("getJoypadBind", ()))
    })?)?;
    methods.raw_set("gearLabel", lua.create_function(|_, (car, neutral): (Table, Table)| {
        let mut state = (car, None::<Table>, None::<mlua::String>);
        let label = crate::native_methods::migrated_e36613b6a3b6391e192b(&mut state, View::Car,
            |s, _| {
                s.1 = Some(s.0.raw_get::<Option<Table>>("gear")?.unwrap_or_else(|| neutral.clone()));
                Ok(Some(View::Gear))
            },
            |s, _| {
                s.2 = s.1.as_ref().ok_or_else(|| mlua::Error::runtime("missing transmission gear"))?
                    .call_method::<Option<mlua::String>>("getString", ())?;
                Ok::<_, mlua::Error>(s.2.as_ref().map(|_| View::Letter))
            })?;
        Ok(label.and(state.2))
    })?)?;
    methods.raw_set("height", lua.create_function(|_, frame: Table| {
        let mut state = (frame, None::<Table>);
        crate::native_methods::migrated_a9f4b2c547569036f7a7(&mut state, View::Car,
            |_, _| Ok(Some(View::Frame)),
            |s, _| {
                s.1 = Some(s.0.raw_get::<Table>("origin")?);
                Ok(Some(View::Origin))
            },
            |s, _| s.1.as_ref().ok_or_else(|| mlua::Error::runtime("missing vehicle origin"))?
                .get::<f32>("y"))
    })?)?;
    install_cabin_routes(lua,&methods)?;
    methods.raw_set("beginAttach", lua.create_function(|_, (clock, old): (mlua::Function, i64)| {
        let mut stamp = old;
        crate::native_methods::migrated_4a8bfc3d8b5f1e30ff1f(&mut stamp, View::Car, |_| clock.call::<i64>(()),
            |s, _, value| { *s = value; Ok(()) })?;
        Ok(stamp)
    })?)?;
    methods.raw_set("endAttach", lua.create_function(|_, mut stamp: i64| {
        crate::native_methods::migrated_cecf3eb94f2b84d36ea2(&mut stamp);
        Ok(stamp)
    })?)?;
    methods.raw_set("thumpSound", lua.create_function(|_, (mut slot, add): (bool, bool)| {
        crate::native_methods::migrated_2af42330acd42f81ef0d(&mut slot, add);
        Ok(slot)
    })?)?;
    Ok(methods)
}

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float = lua.create_function(|_, n: f32| Ok(n))?;
    lua.load(CABINS).set_mode(ChunkMode::Text).call::<()>((api, float, cabin_views(lua)?))
}

const CABINS: &str = r#"
local api,float,cabin=...
local function methods()
    local t={__metatable=false}
    t.__index=t
    return t
end
local car,parts,part,door,window=methods(),methods(),methods(),methods(),methods()
local partReceivers=setmetatable({},{__mode='k'})
function api.isEntityPart(value) return partReceivers[value]==true end
local unloaded=setmetatable({},{__mode='k'})
local byId,passengers={},{}
local roster=api.onlineRoster
local visible=HashSet.new()
function api.cell:getVehicles() return visible end
function getVehicleById(id)
    if type(id)=='number' then return byId[(math.modf(id)+32768)%65536-32768] end
end
function car:getId() return self.id end
function car:isRemovedFromWorld() return cabin.removed(self.removedFromWorld==true) end
function car:getThumpCondition() return cabin.condition() end
function car:getThumpableFor(chr) return cabin.target() end
function car:shouldSnapZToCurrentSquare() return cabin.snap(self) end
function car:getJoypad() return cabin.joypad(self,instanceof) end
function car:getScriptName() return self.script end
function car:getScript()
    return getScriptManager():getVehicle(self.script)
end
function car:getSkinIndex() return self.skin end
function car:getColorHue() return self.hue end
function car:getColorSaturation() return self.saturation end
function car:getColorValue() return self.brightness end
function car:getRust() return self.rust end
function car:getKeyId() return self.keyId end
function car:getKeySpawned()
    return self.keySpawned or (not api.previewCar(self) and api.vehicleKeyPicked and api.vehicleKeyPicked(self)) or false
end
function car:isCreated() return self.created end
function car:getHeadlightsOn() return self.headlights end
function car:getHeadlightCanEmmitLight()
    if self:getBatteryCharge()<=0 then return false end
    local l=self:getPartById('HeadlightLeft')
    if l and l:getInventoryItem() then return true end
    local r=self:getPartById('HeadlightRight')
    return r~=nil and r:getInventoryItem()~=nil
end
function car:getMechanicalID() return self.mechanicalId end
function car:getRegulatorSpeed() return self.regulator or 0 end
function car:isPreviouslyMoved()
    return self.moved or (not api.previewCar(self) and api.vehicleKeyPicked and api.vehicleKeyPicked(self)) or false
end
function car:isPreviouslyEntered() return self.entered end
function car:getX() return self.x end
function car:getY() return self.y end
function car:getZ() return self.z end
local function projectedSquare(self) return api.retainedSquare(self.x,self.y,self.z) end
function car:getParts() return self.parts end
function car:getMaxPassengers() return #self.seats end
function car:getPassenger(seat) return self.seats[seat+1] end
function car:getCharacter(seat)
    local s=self:getPassenger(seat)
    if s then return s.character end
end
function car:getSeat(actor)
    for i,s in ipairs(self.seats) do if s.character==actor then return i-1 end end
    return -1
end
function car:hasPassenger()
    for _,s in ipairs(self.seats) do if s.character then return true end end
    return false
end
function car:getDriver() return self:getCharacter(0) end
function car:isDriver(actor) return self:getSeat(actor)==0 end
function car:getPassengerDoor(seat)
    local s=self:getPassenger(seat)
    if s and s.door then return self:getPartByIndex(s.door) end
end
function car:canSwitchSeat(from,to)
    local s=self:getPassenger(from)
    if s and s.switches==nil then return self:getSwitchSeat(from,to)~=nil end
    return s~=nil and s.switches~=nil and self:getPassenger(to)~=nil and math.floor(s.switches/2^to)%2==1
end
function car:isSeatInstalled(seat)
    local p=self:getPartForSeatContainer(seat)
    return p~=nil and p[3]==true
end
function car:isSeatHoldingItems(seat)
    local p=seat
    if type(seat)=='number' then p=self:getPartForSeatContainer(seat) end
    local inv=p and p:getItemContainer()
    return inv~=nil and not inv:isEmpty() and inv:getContentsWeight()*4>inv:getCapacity()
end
function car:isSeatOccupied(seat) return self:isSeatHoldingItems(seat) or self:getCharacter(seat)~=nil end
-- A parked car supplies an engine snapshot. State transitions below apply to
-- that snapshot alone. A callback cannot transmit an update or move the host car.
local engine=methods()
local function states() return api.enumClass('zombie.vehicles.BaseVehicle$engineStateTypes') end
local function reasons() return api.enumClass('zombie.vehicles.VehicleEngineStateChangeReason') end
local function makeEngine(vehicle,p)
    local instance=setmetatable({owner=vehicle,part=p,state=states().Idle,stamp=0,speed=0,
        listeners={},power=0,loudness=0,quality=0},engine)
    instance:load(false,vehicle.loudness or 0,vehicle.quality or 0,vehicle.power or 0)
    instance:addListener(vehicle)
    return instance
end
function engine:load(running,loudness,quality,power)
    if running then self.state=states().Running end
    self.loudness,self.quality,self.power=loudness,quality,power
end
function engine:setFeatures(quality,loudness,power)
    self.quality=math.max(0,math.min(100,quality))
    self.loudness,self.power=math.modf(float(loudness*float(.37037036))),power
end
function engine:getQuality() return self.quality end
function engine:getLoudness() return self.loudness end
function engine:getPower() return self.power end
function engine:getSpeed() return self.speed end
function engine:setPower(n) self.power=n end
function engine:setLoudness(n) self.loudness=n end
function engine:setSpeed(n) self.speed=n end
function engine:addEngineSpeed(n) self.speed=self.speed+n end
function engine:getOwner() return self.owner end
function engine:getX() return self.owner:getX() end
function engine:getY() return self.owner:getY() end
function engine:getZ() return self.owner:getZ() end
function engine:getXi() return math.floor(self:getX()) end
function engine:getYi() return math.floor(self:getY()) end
function engine:getZi() return math.floor(self:getZ()) end
function engine:getUpdateStateTime() return self.stamp end
function engine:getState() return self.state end
function engine:getStateChangeReason() return self.reason end
function engine:softReset() self.state=states().Idle end
function engine:addListener(listener)
    assert(listener and not self.listeners[listener],'duplicate engine listener')
    self.listeners[listener]=true
end
function engine:replaceListener(old,new)
    assert(old and new)
    self.listeners[old],self.listeners[new]=nil,true
end
function engine:notifyListeners(old,new,reason)
    local copy={}
    for listener in pairs(self.listeners) do copy[#copy+1]=listener end
    for _,listener in ipairs(copy) do
        if type(listener)=='function' then listener(old,new,reason)
        else listener:onEngineStateChanged(old,new,reason) end
    end
end
function engine:isRunning() return self.state==states().Running end
function engine:isStarting()
    local s=states()
    return self.state==s.Starting or self.state==s.StartingFailed or self.state==s.StartingSuccess
end
function engine:isStarted() return self:isStarting() or self.state==states().RetryingStarting end
local function transition(e,name,reason)
    local old=e.state
    e.state,e.stamp=states()[name],getTimeInMillis()
    if name=='StartingFailed' or name=='ShuttingDown' then e.reason=reason end
    if name~='Idle' then e:notifyListeners(old,e.state,reason) end
end
for _,key in ipairs({'Idle','Starting','StartingSuccess','RetryingStarting','Running','Stalling'}) do
    local method='do'..key
    engine[method]=function(self) transition(self,key) end
    car['engineDo'..key]=function(self) self:getVehicleEngine()[method](self:getVehicleEngine()) end
end
function engine:doStartingFailed(reason) transition(self,'StartingFailed',reason) end
function engine:doStartingFailedNoPower() self:doStartingFailed(reasons().NoPower) end
function engine:doShuttingDown(reason) transition(self,'ShuttingDown',reason or reasons().TurnedOff) end
function engine:shutOff(reason)
    if self.owner:hasEnoughGasToRun() then self:doShuttingDown(reason) else self:doStalling() end
end
function engine:shouldAutoShutDown() return self:isRunning() and not self.owner:isEngineWorking() end
function engine:getAutoShutDownReason()
    return self.owner:hasEnoughGasToRun() and reasons().EngineNotWorking or reasons().OutOfFuel
end
function part:getVehicleEngine() return self.engine end
function car:getVehicleEngine()
    local p=self:getEngine()
    if p then
        p.engine=p.engine or makeEngine(self,p)
        return p.engine
    end
    self.absent=self.absent or makeEngine(self,nil)
    return self.absent
end
function car:engineDoStartingFailed(reason)
    if reason==nil or type(reason)=='string' then reason=reasons().EngineNotWorking end
    self:getVehicleEngine():doStartingFailed(reason)
end
function car:engineDoStartingFailedNoPower() self:getVehicleEngine():doStartingFailedNoPower() end
function car:engineDoShuttingDown(reason)
    if type(reason)=='string' then reason=reasons().EngineNotWorking end
    self:getVehicleEngine():doShuttingDown(reason)
end
function car:shutOff() self:getVehicleEngine():shutOff() end
function car:isEngineRunning() return self:getEngine()~=nil and self:getVehicleEngine():isRunning() end
function car:isEngineStarted() return self:getVehicleEngine():isStarted() end
function car:isStarting() return self:getVehicleEngine():isStarting() end
function car:getEngineState() return self:getEngine() and self:getVehicleEngine():getState() or states().Idle end
function car:getEngineSpeed() return self:getEngine() and self:getVehicleEngine():getSpeed() or 0 end
function car:setEngineSpeed(n) self:getVehicleEngine():setSpeed(n) end
function car:addEngineSpeed(n) self:getVehicleEngine():addEngineSpeed(n) end
function car:setEngineFeature(q,l,p) self:getVehicleEngine():setFeatures(q,l,p) end
function car:getEngineQuality() return self:getEngine() and self:getVehicleEngine():getQuality() or 0 end
function car:getEnginePower() return self:getEngine() and self:getVehicleEngine():getPower() or 0 end
function car:getEngineLoudness() return self:getEngine() and self:getVehicleEngine():getLoudness() or 0 end
function parts:getScript() return self.owner:getScript() end
function parts:callLuaBoolean(path,...)
    local f=api.scriptFunction(path)
    if f then return f(...) end
end
function parts:callLuaVoid(path,...)
    local f=api.scriptFunction(path)
    if f then f(...) end
end
function parts:isEngineWorking()
    for _,p in ipairs(self) do
        local fn=p:getLuaFunction('checkEngine')
        if fn and not self:callLuaBoolean(fn,self.owner,p) then return false end
    end
    return true
end
function parts:isPartMissingUninstallableItem(p)
    local types=p:getItemType()
    return p.created and types~=nil and not types:isEmpty() and not p[3] and p:getTable('install')==nil
end
function car:isEngineWorking() return self.parts:isEngineWorking() end
function parts:getBatteryCharge()
    local p=self:getBattery()
    if not p or not p[3] then return 0 end
    if p.installed and p.installed:IsDrainable() then return p.installed:getCurrentUsesFloat() end
    return p.charge
end
function car:getBatteryCharge() return self.parts:getBatteryCharge() end
function car:getGasRemaining()
    local p=self:getGasTank()
    if p then return p:getContainerContentAmount() end
    return 0
end
function car:hasEnoughGasToRun()
    local amount=self:getGasRemaining()
    return amount~=nil and math.floor(amount*1000+.5)>0
end
function car:windowsOpen()
    local count=0
    for _,p in ipairs(self.parts) do if p.window and p.window:isOpen() then count=count+1 end end
    return count
end
function car:getLightCount() return #self.lights end
function car:getLightByIndex(n) return self.lights[n+1] end
function car:hasHeadlights() return self:getLightCount()>0 end
function car:hasLighter()
    local s=self:getScript()
    return s~=nil and s:hasLighter()
end
function car:getMaxSpeed() return self.maxSpeed end
function car:setMaxSpeed(n) self.maxSpeed=float(n) end
function car:getInitialMass() return self.initialMass end
function car:setInitialMass(n) self.initialMass=float(n) end
function car:getMass() if not self.mass then self:updateTotalMass() end if self.mass then return self.mass<0 and 1 or self.mass end end
function car:setMass(n) self.mass=float(n) end
function car:updateTotalMass()
    -- A compartment without an authorized projection may hold additional mass.
    -- Do not infer an empty compartment, or nominal weight for an opaque part.
    self.mass=nil
    if not self.initialMass then return end
    local total=0
    for _,p in ipairs(self.parts) do
        if p.hasCargo then
            local inv=p:getItemContainer()
            if not inv then return end
            total=float(total+inv:getCapacityWeight())
        end
        if p[3] then
            if not p.installedWeight then return end
            total=float(total+p.installedWeight)
        end
    end
    self.mass=math.floor(float(total+self.initialMass)+.5)
end
function part:getContainerContentType()
    local s=self:getScriptPart()
    if s and s.container then return s.container.contentType end
end
function part:getContainerContentAmount()
    if not self:isContainer() then return 0 end
    if self.savedData and not self.fields then return nil end
    local amount=self.fields and self.fields.contentAmount
    return type(amount)=='number' and float(amount) or 0
end
function part:setContainerContentAmount(amount,force,skipMass)
    local s=self:getScriptPart()
    if not s or not s.container then return end
    local data=self:getModData()
    if not data then return end
    local max=self.maximum or s.container.capacity
    data.contentAmount=float(math.max(0,force and amount or math.min(amount,max)))
    if not skipMass then self.owner:updateTotalMass() end
end
function part:getDurability() return self.durability or 0 end
function part:setDurability(n) if n>0 then self.durability=float(n) end end
function getVehicleInfo(v)
    if not v then return nil end
    local spec,gas,heater=v:getScript(),v:getGasTank(),v:getHeater()
    local info={name=spec and spec:getName() or v:getScriptName(),weight=v:getMass(),speed=v:getMaxSpeed(),
        engine_running=v:isEngineRunning(),engine_started=v:isEngineStarted(),engine_quality=v:getEngineQuality(),
        engine_loudness=v:getEngineLoudness(),engine_power=v:getEnginePower(),battery_isset=v:getBattery()~=nil,
        battery_charge=v:getBatteryCharge(),headlights_set=v:hasHeadlights(),headlights_on=v:getHeadlightsOn(),
        heater_isset=heater~=nil}
    if gas then info.gas_amount,info.gas_capacity=gas:getContainerContentAmount(),gas:getContainerCapacity() end
    if heater then
        local data=heater:getModData()
        if data then info.heater_on=data.active==true end
    end
    for _,k in ipairs({'frontEndDurability','rearEndDurability','currentFrontEndDurability','currentRearEndDurability'}) do
        if v[k] then info[k]=tostring(v[k]) end
    end
    for _,side in ipairs({'Left','Right'}) do
        local d=v:getPartById('DoorFront'..side)
        local name='door'..side:lower()..'_'
        info[name..'exist']=d~=nil
        if d then
            local door=d:getDoor()
            if door then
                info[name..'open'],info[name..'locked'],info[name..'lockbroken']=door:isOpen(),door:isLocked(),door:isLockBroken()
            end
            local w=d:findWindow()
            name='window'..side:lower()..'_'
            info[name..'exist']=w~=nil
            if w then info[name..'open'],info[name..'health']=w:isOpen(),w:getHealth() end
        end
    end
    return info
end
function car:getHeater() return self:getPartById('Heater') end
function car:getGasTank() return self:getPartById('GasTank') end
-- This projection is only built for the stationary fleet. A moving
-- vehicle needs a separate source of velocity and controller data.
function car:getCurrentSpeedKmHour()
    if self.physics and not self.physics.isEnable then
        local d=self:getDriver()
        if not d or not instanceof(d,'IsoPlayer') or d:isLocalPlayer() then self.speed=0 end
    end
    return self.speed
end
function car:getCurrentAbsoluteSpeedKmHour() return math.abs(self:getCurrentSpeedKmHour()) end
function car:isStopped() return self:getCurrentAbsoluteSpeedKmHour()<0.8 end
function parts:getOwner() return self.owner end
function parts:getVehicle() if not unloaded[self.owner] then return self.owner end end
function parts:size() return #self end
function parts:isEmpty() return #self==0 end
function parts:getPartCount() return #self end
function parts:getPartByIndex(index) return self[index+1] end
parts.get=parts.getPartByIndex
function parts:getPartById(name) return self.byName[name] end
function parts:getPartByPartId(token)
    if token then return self:getPartById(tostring(token)) end
end
function parts:indexOf(p)
    for i,v in ipairs(self) do if v==p then return i-1 end end
    return -1
end
function parts:contains(p) return self:indexOf(p)>=0 end
function parts:getPartIndex(name)
    local p=self:getPartById(name)
    return p and p:getIndex() or -1
end
function parts:getNumberOfPartsWithContainers()
    local count=0
    for _,p in ipairs(self) do if p:isContainer() then count=count+1 end end
    return count
end
function parts:getPartForSeatContainer(seat)
    local s=self.owner:getPassenger(seat)
    if s and s.mount then return self:getPartByIndex(s.mount) end
end
function parts:getTrunkDoorPart() return self:getPartById('TrunkDoor') end
function parts:getTrailerTrunkPart() return self:getPartById('TrailerTrunk') end
function parts:getBattery() return self:getPartById('Battery') end
function parts:getEngine() return self:getPartById('Engine') end
function parts:getTrunkPart() return self:getPartById('TruckBed') or self:getPartById('TruckBedOpen') end
function parts:getEngineCondition()
    local engine=self:getEngine()
    return engine and engine:getCondition() or 0
end
function parts:getVehicleItemContainers(value,predicate,out)
    out=out or ArrayList.new()
    for _,p in ipairs(self) do
        local inv=p:getItemContainer()
        if inv and predicate(value,inv) and not out:contains(inv) then out:add(inv) end
    end
    return out
end
function car:getPartCount(...) return self.parts:getPartCount(...) end
function car:getPartByIndex(...) return self.parts:getPartByIndex(...) end
function car:getPartById(...) return self.parts:getPartById(...) end
function car:getPartByPartId(...) return self.parts:getPartByPartId(...) end
function car:getPartIndex(...) return self.parts:getPartIndex(...) end
function car:getNumberOfPartsWithContainers(...) return self.parts:getNumberOfPartsWithContainers(...) end
function car:getPartForSeatContainer(...) return self.parts:getPartForSeatContainer(...) end
function car:getVehicleItemContainers(...) return self.parts:getVehicleItemContainers(...) end
function car:getBattery(...) return self.parts:getBattery(...) end
function car:getEngine(...) return self.parts:getEngine(...) end
function car:getEngineCondition(...) return self.parts:getEngineCondition(...) end
function car:getTrunkDoorPart(...) return self.parts:getTrunkDoorPart(...) end
function car:getTrailerTrunkPart(...) return self.parts:getTrailerTrunkPart(...) end
function car:getTrunkPart(...) return self.parts:getTrunkPart(...) end
-- These are detached script values. A script editing a lamp or a part
-- never gains a vehicle movement, equipment, or cargo capability.
local light=methods()
VehicleLight={new=function()
    return setmetatable({offset=Vector3f.new(),active=false,dist=16,intensity=1,dot=float(.96),
        focusing=0,r=1,g=float(210/255),b=float(180/255)},light)
end}
function light:getActive() return self.active end
function light:setActive(value) self.active=value end
function light:getIntensity() return self.intensity end
function light:getDistanization() return self.dist end
function light:getFocusing() return self.focusing end
function light:canFocusingUp() return self.focusing~=0 end
function light:canFocusingDown() return self.focusing~=1 end
function light:setFocusingUp()
    local f=self.focusing
    if f~=0 then self.focusing=f<4 and 4 or f<10 and 10 or f<30 and 30 or f<100 and 100 or 0 end
end
function light:setFocusingDown()
    local f=self.focusing
    if f~=1 then self.focusing=f==0 and 100 or f>30 and 30 or f>10 and 10 or f>4 and 4 or 1 end
end
function light:save(out)
    out:put(self.active and 1 or 0)
    out:putFloat(self.offset.x)
    out:putFloat(self.offset.y)
    out:putFloat(self.intensity)
    out:putFloat(self.dist)
    out:putInt(self.focusing)
end
function light:load(input,version)
    local active,x,y=input:get()~=0,input:getFloat(),input:getFloat()
    local intensity,dist,focus=input:getFloat(),input:getFloat(),input:getInt()
    self.offset:set(x,y,self.offset.z)
    self.active,self.intensity,self.dist,self.focusing=active,intensity,dist,focus
end
function part:createSpotLight(x,y,distance,intensity,dot,focus)
    local lamp=self.light or VehicleLight.new()
    lamp.offset:set(x,y,0)
    lamp.dist,lamp.intensity,lamp.dot,lamp.focusing=float(distance),float(intensity),float(dot),math.modf(focus)
    self.light=lamp
end
function part:createSpotLightColor(x,y,distance,intensity,dot,focus,r,g,b)
    self:createSpotLight(x,y,distance,intensity,dot,focus)
    self.light.r,self.light.g,self.light.b=float(r),float(g),float(b)
end
function part:getLight() return self.light end
local function adjusted(self,field)
    if not self.light then return 0 end
    local half=float(self.light[field]*.5)
    return float(half+float(half*float(self:getCondition()/100)))
end
function part:getLightDistance() return adjusted(self,'dist') end
function part:getLightIntensity() return adjusted(self,'intensity') end
function part:getLightFocusing()
    if not self.light then return 0 end
    return 20+math.modf(float(80*float(1-float(self:getCondition()/100))))
end
function part:setLightActive(value)
    if not self.light or self.light.active==value then return end
    self.light:setActive(value)
    local owner=self:getOwner()
    if owner and owner.transmitPartLight then owner:transmitPartLight(self) end
end
function window:getOpenDelta() return self.delta end
function window:setOpenDelta(delta) self.delta=float(delta) end
function part:getGameEntityType() return GameEntityType.VehiclePart end
function part:getEntityNetID() return self.owner:getId()*2147483648+self.index end
function part:isEntityValid() return self.owner~=nil and self.owner:getPartByIndex(self.index)==self end
function part:getX() return self.owner:getX() end
function part:getY() return self.owner:getY() end
function part:getZ() return self.owner:getZ() end
function part:getSquare() return self.owner:getSquare() end
function part:hasModData() return self.fields~=nil and next(self.fields)~=nil end
function part:getModData()
    if not self.fields and not self.savedData then self.fields={} end
    return self.fields
end
function part:getEnclosingDoor()
    local seen,p={},self
    while p and not seen[p] do
        if p.door then return p.door end
        seen[p],p=true,p.parent
    end
end
local function duplicate(value)
    if type(value)~='table' then return value end
    local copy={}
    for k,v in pairs(value) do copy[k]=duplicate(v) end
    return copy
end
function part:getTable(id)
    local s=self:getScriptPart()
    if s and s.tables then return duplicate(s.tables:get(id)) end
end
function part:getLuaFunction(name)
    local s=self:getScriptPart()
    if s and s.luaFunctions then return s.luaFunctions:get(name) end
end
function part:getAnimById(id)
    local s=self:getScriptPart()
    if s and s.anims then return s:getAnimById(id) end
end
function part:getScriptModelById(id)
    local s=self:getScriptPart()
    if s and s.models then
        for i=0,s.models:size()-1 do
            local m=s.models:get(i)
            if m.id==id then return m end
        end
    end
end
function part:getWheelIndex()
    local s=self:getScriptPart()
    if s and s.wheel then
        local def=self.owner:getScript()
        for i=0,def:getWheelCount()-1 do
            if def:getWheel(i).id==s.wheel then return i end
        end
    end
    return -1
end
function part:getArea() local s=self:getScriptPart() if s then return s.area end end
function part:getMechanicArea() local s=self:getScriptPart() if s then return s:getMechanicArea() end end
function part:getItemType() local s=self:getScriptPart() if s then return s.itemType end end
function part:isSetAllModelsVisible() local s=self:getScriptPart() return s~=nil and s.setAllModelsVisible end
local function sound(self,key)
    local s=self:getScriptPart()
    if self:isContainer() and s and s.container then return s.container:getSoundByID(key) end
end
function part:getContainerOpenSound() return sound(self,SoundMapKey.CONTAINER_OPEN) end
function part:getContainerCloseSound() return sound(self,SoundMapKey.CONTAINER_CLOSE) end
function part:getContainerTakeSound() return sound(self,SoundMapKey.CONTAINER_TAKE) end
function part:getContainerPutSound() return sound(self,SoundMapKey.CONTAINER_PUT) end
function part:getCategory() return self.category end
function part:setCategory(value) self.category=value end
function part:isSpecificItem() return self.specific end
function part:setSpecificItem(value) self.specific=value end
function part:getLastUpdated() return self.lastUpdated end
function part:setLastUpdated(value) self.lastUpdated=float(value) end
function part:getWheelFriction() return self.friction end
function part:setWheelFriction(value) self.friction=float(value) end
function part:getSuspensionCompression() return self.compression end
function part:setSuspensionCompression(value) self.compression=float(value) end
function part:getSuspensionDamping() return self.damping end
function part:setSuspensionDamping(value) self.damping=float(value) end
function part:getMechanicSkillInstaller() return self.installer end
function part:setMechanicSkillInstaller(value) self.installer=math.modf(value) end
VehiclePart=VehiclePart or {}
function VehiclePart.getNumberByCondition(value,cond,minimum)
    local scaled=float(cond+float(float(20*float(100-cond))/100))
    local n=math.max(minimum,float(value*float(scaled/100)))
    return float(math.floor(float(n*100)+.5)/100)
end
part.getNumberByCondition=VehiclePart.getNumberByCondition
function part:clearFlags() self.flags=0 end
local function overlap(flags,mask)
    local bits,place=0,1
    for i=1,16 do
        if flags%2==1 and mask%2==1 then bits=bits+place end
        flags,mask,place=math.floor(flags/2),math.floor(mask/2),place*2
    end
    return bits
end
function part:getFlag(mask) return overlap(self.flags,mask)~=0 end
function part:setFlag(mask) self.flags=(self.flags+mask-overlap(self.flags,mask))%65536 end
function part:getOwner() return self.owner end
function part:getVehicle() if not unloaded[self.owner] then return self.owner end end
function part:getScriptPart()
    if self.hasOverride then return self.scriptOverride end
    local def=self.owner:getScript()
    if def then return def:getPartById(self:getId()) end
end
function part:getId() return self.scriptOverride and self.scriptOverride.id or self[1] end
function part:getIndex() return self.index end
function part:getCondition() return self[2] end
function part:getWindow() return self.window end
function part:getDoor() return self.door end
function part:isSeat() return self.seat~=nil end
function part:isContainer()
    local s=self:getScriptPart()
    return self.capacity~=nil or s~=nil and s.container~=nil
end
function part:getContainerSeatNumber() return self.seat or -1 end
function part:isVehicleTrunk() return self[1]~=nil and api.textContains(self[1],'TruckBed') end
function part:getItemContainer()
    if self.rows then
        local inv=api.inventorySnapshot(self.rows,self.owner)
        inv.vehiclePart,inv.kind,inv.square=self,self:getId(),self.owner:getSquare()
        inv.explored,inv.looted=true,self.rows.looted
        self.inv,self.rows=inv,nil
    end
    return self.inv
end
function part:getContainerCapacity(chr)
    local inv=self:getItemContainer()
    if not inv then
        if self.capacity then return self.capacity end
        local spec=self:getScriptPart()
        if not spec or not spec.container then return 0 end
        if not self.maximum then return spec.container.capacity end
        if not spec.container.conditionAffectsCapacity then return self.maximum end
        return (math.modf(VehiclePart.getNumberByCondition(self.maximum,self:getCondition(),5)))
    end
    if chr then return inv:getEffectiveCapacity(chr) end
    return inv:getCapacity()
end
function window:getPart() return self.part end
function window:isOpen() return self.part[7] end
function window:getHealth() return self.part:getCondition() end
function window:isDestroyed() return self:getHealth()==0 end
function window:isHittable() return self.part[3] and not self:isDestroyed() and not self:isOpen() end
function door:isOpen() return self.part[4] end
function door:isLocked() return self.part[5] end
function door:isLockBroken() return self.part[6] end
function part:getParent() return self.parent end
function part:addChild(child)
    self.children=self.children or {}
    self.children[#self.children+1]=child
end
function part:getChildCount() return self.children and #self.children or 0 end
function part:getChild(i) if self.children then return self.children[i+1] end end
function part:getChildWindow()
    for i=0,self:getChildCount()-1 do
        local child=self:getChild(i)
        if child:getWindow() then return child end
    end
end
function part:findWindow()
    local child=self:getChildWindow()
    if child then return child:getWindow() end
end
local function canChange(car,p,actor,action)
    if not p or not actor or p:getVehicle()~=car then return false end
    local door=p:getDoor()
    if not door or door:isLockBroken() then return false end
    if action=='lock' and door:isLocked() then return false end
    if not door:isLocked() then
        if action=='open' then return true end
        if action=='unlock' then return false end
    end
    if car:getSeat(actor)~=-1 then return true end
    local key=car:getKeyId()
    if key~=nil and actor:getInventory():haveThisKeyId(key) then return true end
    local child=p:getChildWindow()
    if not child then return false end
    local window=child:getWindow()
    return not child[3] or window:isOpen() or window:isDestroyed()
end
function car:canOpenDoor(p,actor) return canChange(self,p,actor,'open') end
function car:canLockDoor(p,actor) return canChange(self,p,actor,'lock') end
function car:canUnlockDoor(p,actor) return canChange(self,p,actor,'unlock') end
local c=api.containerMethods
function c:getVehiclePart() return self.vehiclePart end
function c:isVehiclePart() return self:getVehiclePart()~=nil end
function c:isVehicleSeat()
    local p=self:getVehiclePart()
    return p~=nil and p:isSeat()
end
function c:getVehiclePartOwner()
    if self:isVehiclePart() then return self:getVehiclePart():getOwner() end
end
function c:getVehicle()
    if self:isVehiclePart() then return self:getVehiclePart():getVehicle() end
end
function c:isOccupiedVehicleSeat()
    local v=self:getVehicle()
    return v~=nil and self:isVehicleSeat() and v:getCharacter(self.vehiclePart:getContainerSeatNumber())~=nil
end
function c:getVehicleSeatDoorPart()
    if not self:isVehicleSeat() then return end
    local car=self:getVehicle()
    local number=self.vehiclePart:getContainerSeatNumber()
    if car and number>=0 then return car:getPassengerDoor(number) end
end
function c:getVehicleSeatDoor()
    local p=self:getVehicleSeatDoorPart()
    if p then return p:getDoor() end
end
function c:getVehicleDoorPart()
    if self:isVehicleSeat() then return self:getVehicleSeatDoorPart() end
    local p=self:getVehiclePart()
    if not p then return end
    if p:isVehicleTrunk() then
        local owner=self:getVehiclePartOwner()
        if not owner then return end
        local trunk=owner:getTrunkDoorPart()
        if trunk and trunk:getDoor() then return trunk end
    end
    if p:getDoor() then return p end
end
function c:getVehicleDoor()
    if self:isVehicleSeat() then return self:getVehicleSeatDoor() end
    local p=self:getVehicleDoorPart()
    if p then return p:getDoor() end
end
function c:doesVehicleDoorNeedOpening()
    local d=self:getVehicleDoor()
    return d~=nil and not d:isOpen()
end
function c:canCharacterOpenVehicleDoor(actor)
    local car=self:getVehicle()
    return car~=nil and car:canOpenDoor(self:getVehicleDoorPart(),actor)
end
function c:canCharacterUnlockVehicleDoor(actor)
    local car=self:getVehicle()
    return car~=nil and car:canUnlockDoor(self:getVehicleDoorPart(),actor)
end
function c:isLockedToCharacter(actor)
    local parent=self:getParent()
    return parent~=nil and parent.isLockedToCharacter~=nil and parent:isLockedToCharacter(actor)
end
local function getVehicle(actor) return passengers[actor] end
local function isDriving(actor)
    local v=getVehicle(actor)
    return v~=nil and v:getDriver()==actor and not v:isStopped()
end
-- A view is rebuilt from a parked save at each projection. Neither the
-- light update bits nor callbacks on these objects enqueue fleet writes.
local function changed(v,mask)
    local value=v.updateFlags or 0
    v.updateFlags=value+mask-overlap(value,mask)
end
local lights,siren=methods(),methods()
local function freshLights()
    return setmetatable({mode=0,light=0,startTime=0},lights)
end
local function freshSiren() return setmetatable({mode=0},siren) end
LightbarLightsMode={new=freshLights}
LightbarSirenMode={new=freshSiren}
function lights:get() return self.mode end
function lights:isEnable() return self.mode~=0 end
function lights:start() self.startTime=getTimeInMillis() end
function lights:set(mode)
    mode=math.modf(mode)
    self.mode=math.min(3,math.max(0,mode))
    if mode>=1 and mode<=3 then self:start() end
end
local cycles={
    {1000,50,0,450,1,550,0,950,2,1000,0},
    {1000,50,0,250,1,300,0,500,1,550,0,750,2,800,0,1000,2},
    {300,25,0,125,1,175,0,275,2,300,0}
}
function lights:update()
    local pattern=cycles[self.mode]
    self.light=0
    if not pattern then return end
    local t=math.fmod(getTimeInMillis()-self.startTime,pattern[1])
    for i=2,#pattern,2 do
        if t<pattern[i] then self.light=pattern[i+1] return end
    end
end
function lights:getLightTexIndex() return self.light end
siren.get,siren.isEnable=lights.get,lights.isEnable
function siren:set(mode) self.mode=math.min(3,math.max(0,(math.modf(mode)))) end
function siren:getSoundName(bar)
    if self:isEnable() then return bar['soundSiren'..(self.mode-1)] end
    return ''
end
function car:getXi() return math.floor(self.x) end
function car:getYi() return math.floor(self.y) end
function car:getZi() return math.floor(self.z) end
function car:getLightbarLightsModeObject() return self.lightbarLightsMode end
function car:getLightbarSirenModeObject() return self.lightbarSirenMode end
function car:getLightbarSirenMode() return self.lightbarSirenMode:get() end
function car:setLightbarLightsMode(mode)
    self.lightbarLightsMode:set(mode)
    changed(self,1024)
end
function car:setLightbarSirenMode(mode)
    self.lightbarSirenMode:set(mode)
    changed(self,1024)
end
function car:setHeadlightsOn(on)
    if self.headlights~=on then self.headlights=on changed(self,8) end
end
car.setHeadlightsOnSilently=car.setHeadlightsOn
function car:setStoplightsOn(on)
    if self.stoplights~=on then self.stoplights=on changed(self,8) end
end
function car:getStoplightsOn() return self.stoplights end
function car:getWindowLightsOn() return self.windowLights end
function car:setWindowLightsOn(on) self.windowLights=on end
function car:getTowAttachmentSelf() return self.towSelf end
function car:getTowAttachmentOther() return self.towOther end
function car:getBloodIntensity(key)
    return float(((self.stains and self.stains[key]) or 0)/100)
end
function car:isKeyIsOnDoor() return self.keyOnDoor end
function car:isHotwired() return self.hotwired end
function car:isHotwiredBroken() return self.hotwiredBroken end
function car:isBackSignalEmitting() return self.backSignal end
function car:isHornSounding() return self.horn end
function car:isBackupBeeperSounding() return self.backSignal end
function car:isDoorAlarmSounding()
    if self:isEngineRunning() then
        for i=0,self:getMaxPassengers()-1 do
            local p=self:getPassengerDoor(i)
            if p and p[3] and p:getDoor() and p:getDoor():isOpen() then return true end
        end
    end
    return false
end
function car:isAnyListenerInside()
    for seat=0,self:getMaxPassengers()-1 do
        local actor=self:getCharacter(seat)
        if actor and actor.isLocalPlayer and actor:isLocalPlayer()
            and not actor:hasTrait(CharacterTrait.DEAF) then return true end
    end
    return false
end
function car:hasSiren()
    local script=self:getScript()
    return script~=nil and script:getLightbar().enable==true
end
car.hasLightbar=car.hasSiren
function car:hasBackSignal()
    local script=self:getScript()
    return script~=nil and script:getSounds().backSignalEnable==true
end
function car:hasHorn()
    local script=self:getScript()
    return script~=nil and script:getSounds().hornEnable==true
end
function car:hasAlarm()
    local script=self:getScript()
    return script~=nil and script:getSounds().alarmEnable==true
end
function car:isSirening() return self:hasLightbar() and self:getLightbarSirenMode()>0 end
function car:isSirenActive()
    return self:isSirening() and (self:getBatteryCharge() or 0)>0
end
car.isSirenSounding=car.isSirenActive
function car:getSirenStartTime() return self.sirenStart end
function car:setSirenStartTime(hours) self.sirenStart=hours end
function car:sirenShutoffTimeExpired()
    local limit=getSandboxOptions():getOptionByName('SirenShutoffHours'):getValue()
    if limit<=0 or not self.sirenStart then return false end
    local age=getGameTime():getWorldAgeHours()
    self.sirenStart=GameTime.minHours(self.sirenStart,age)
    return self.sirenStart+limit<age
end
local alarm=methods()
local function newAlarm(owner)
    return setmetatable({owner=owner,startTime=0,elapsed=0,lights=false,sound=false,
        lastNoise=getTimeInMillis()},alarm)
end
VehicleAlarm={new=newAlarm}
function alarm:setOwner(owner) self.owner=owner end
function alarm:setListener(listener) self.listener=listener end
function alarm:setStartTime(hours) self.startTime=hours end
function alarm:getStartTime() return self.startTime end
function alarm:setChosenSound(name) self.name=name and name:find('%S') and name or nil end
function alarm:getChosenSound() self:chooseSound() return self.name end
function alarm:isActive() return self.startTime>0 end
function alarm:isSoundOn() return self.sound end
function alarm:isLightsOn() return self.lights end
function alarm:getScript() return self.owner:getScript() end
function alarm:chooseSound()
    local script=self:getScript()
    local sounds=script and script:getSounds()
    if not sounds or not sounds.alarmEnable then self.name=nil return end
    local a,b=sounds.alarm,sounds.alarmLoop
    if self.name and (a:contains(self.name) or b:contains(self.name)) then return end
    local n=a:size()+b:size()
    if n==0 then self.name=nil return end
    local i=ZombRand(n)
    if i<a:size() then self.name=a:get(i) else self.name=b:get(i-a:size()) end
end
function alarm:isChosenSoundLooping()
    local script=self:getScript()
    if not script then return false end
    self:chooseSound()
    return self.name~=nil and script:getSounds().alarmLoop:contains(self.name)
end
local function notifyAlarm(a,key)
    local event=api.enumClass('zombie.vehicles.VehicleAlarmEvent')[key]
    if a.listener then a.listener:onVehicleAlarmEvent(event) end
end
function alarm:onAlarmStart()
    self.sound=true
    local v,s=self.owner,self:getScript()
    if s and s:getSounds().alarmEnable then
        getWorldSoundManager():addSound(self,v:getXi(),v:getYi(),v:getZi(),150,150,false,0,1,false,true,false,false,true)
    end
    notifyAlarm(self,'ACTIVATED')
end
function alarm:onAlarmStop() self.sound=false notifyAlarm(self,'DEACTIVATED') end
function alarm:setLightsOn() self.lights=true notifyAlarm(self,'LIGHTS_ON') end
function alarm:setLightsOff() self.lights=false notifyAlarm(self,'LIGHTS_OFF') end
function alarm:trigger()
    self.startTime=getGameTime():getWorldAgeHours()
    self.elapsed=0
    if self:isChosenSoundLooping() then self:onAlarmStart() end
end
function alarm:updateWorldSounds()
    if not self.sound or not self:isChosenSoundLooping() then return end
    local now=getTimeInMillis()
    if now-self.lastNoise>=1000 then
        self.lastNoise=now
        local v=self.owner
        getWorldSoundManager():addSoundRepeating(v,v:getXi(),v:getYi(),v:getZi(),150,150,false,true)
    end
end
function alarm:update()
    if self.startTime<=0 then return end
    local charge=self.owner:getBatteryCharge()
    if charge==nil then return end
    if charge<=0 then
        if self.sound then self:onAlarmStop() end
        self.startTime=0
        return
    end
    local clock=getGameTime()
    local age=clock:getWorldAgeHours()
    self.startTime=GameTime.minHours(self.startTime,age)
    if age>=self.startTime+0.66*clock:getDeltaMinutesPerDay() then
        self:onAlarmStop()
        self:setLightsOff()
        self.startTime=0
        return
    end
    local looping=self:isChosenSoundLooping()
    if looping and not self.sound then self:onAlarmStart() end
    self.elapsed=float(self.elapsed+clock:getThirtyFPSMultiplier())
    local turn=math.floor(self.elapsed/24)%2
    if not self.lights and turn==0 then
        if not looping then self:onAlarmStart() end
        self:setLightsOn()
    elseif self.lights and turn==1 then
        if not looping then self:onAlarmStop() end
        self:setLightsOff()
    end
    self:updateWorldSounds()
end
function car:setVehicleAlarm(a)
    self.vehicleAlarm=a
    a:setOwner(self)
    a:setListener(self)
end
function car:getVehicleAlarmObject() return self.vehicleAlarm end
function car:isAlarmed() return self.alarmed end
function car:setPreviouslyEntered(entered) self.entered=entered end
function car:setAlarmed(value)
    self.alarmed=value
    if value then self:setPreviouslyEntered(false) end
end
function car:getChosenAlarmSound() return self.vehicleAlarm:getChosenSound() end
function car:setChosenAlarmSound(name) self.vehicleAlarm:setChosenSound(name) end
function car:chooseAlarmSound() self.vehicleAlarm:chooseSound() end
function car:isAlarmActive()
    return self:hasAlarm() and self.vehicleAlarm:isActive() and (self:getBatteryCharge() or 0)>0
end
function car:isAlarmSoundOn() return self:isAlarmActive() and self.vehicleAlarm:isSoundOn() end
car.isAlarmSounding=car.isAlarmSoundOn
function car:triggerAlarm()
    local trigger=self.alarmed and not self.entered
    self.alarmed=false
    if trigger then self.vehicleAlarm:trigger() end
end
function car:onVehicleAlarmEvent(event)
    local keys=api.enumClass('zombie.vehicles.VehicleAlarmEvent')
    if event==keys.LIGHTS_ON then self:setHeadlightsOn(true)
    elseif event==keys.LIGHTS_OFF then self:setHeadlightsOn(false)
    elseif event==keys.ACTIVATED or event==keys.DEACTIVATED then changed(self,1024) end
end
local function loadSignals(v)
    v.windowLights,v.stoplights,v.updateFlags=false,false,0
    v.lightbarLightsMode,v.lightbarSirenMode=freshLights(),freshSiren()
    v.lightbarLightsMode:set(v.flashMode or 0)
    v.lightbarSirenMode:set(v.sirenMode or 0)
    v:setVehicleAlarm(newAlarm(v))
    if v.alarmStart then v.vehicleAlarm:setStartTime(v.alarmStart) end
    v:setChosenAlarmSound(v.alarmName)
end
-- Private vehicle scripts can carry private animals. Projected cabins
-- never enter this table and cannot receive a replacement cargo root.
do
local previews=setmetatable({},{__mode='k'})
local trailers=setmetatable({},{__mode='k'})
local function state(v) return previews[v] end
-- All generated keys live in the detached cell. The private issuance
-- receipt stays with the vehicle when it moves into or out of metadata.
do
    -- Selector groups from tools/vehicle_keys.py.
    local keyContainers={'counter','officedrawers','shelves','desk','filingcabinet','locker','metal_shelves','tent','shelter','sidetable','plankstash','wardrobe','dresser'}
    local upscale={'Classy','Doctor','Dress','Generic','Golfer','OfficeWorker','Foreman','Priest','Thug','Trader','FitnessInstructor'}
    local sports={'Classy','Doctor','Dress','Generic','Golfer','OfficeWorker','Trader','Bandit','Biker','Redneck','Veteran','Thug','Foreman'}
    local offroad={'Classy','Doctor','Generic','Golfer','Foreman','Trader','Biker','Redneck'}
    local service={'ConstructionWorker','Fossoil','Foreman','Mechanic','MetalWorker'}
    local function contains(haystack,needle) return haystack:find(needle,1,true)~=nil end
    local function any(text,words)
        for _,word in ipairs(words) do if contains(text,word) then return true end end
        return false
    end
    local function eligible(v)
        local p=state(v)
        return p and api.scratchCell(p.cell) and not p.unloaded and not unloaded[v] and not p.retired
            and not p.issuedKey and not v.removedFromWorld and v:getScript() and not v:getKeySpawned()
    end
    local function sameSquare(v,sq)
        return eligible(v) and api.scratchSquare(sq) and state(v).cell==sq:getCell()
    end
    local function keyChance(v)
        local p=state(v)
        if not p then return float(getSandboxOptions():getOptionByName('KeyLootNew'):getValue()*25) end
        if not p.keyChance then
            p.keyChance=float(getSandboxOptions():getOptionByName('KeyLootNew'):getValue()*25)
        end
        return p.keyChance
    end
    local function issued(v)
        state(v).issuedKey,v.keySpawned=true,true
        return true
    end
    local function put(container,item)
        return item and api.isScratchContainer(container) and container:hasRoomFor(nil,item)
            and container:AddItem(item) and item:getContainer()==container
    end
    function api.bundleZombieVehicleKey(v,cell,inv,key)
        if not eligible(v) or state(v).cell~=cell or not cell:getVehicles():contains(v)
            or not api.isScratchContainer(inv) or key:getContainer()~=inv or v:getKeyId()==key:getKeyId() then return end
        local extra=v:createVehicleKey()
        if not extra or extra:getKeyId()~=v:getKeyId() or not put(inv,extra) then return end
        issued(v)
        v:setPreviouslyMoved(true)
        v:keyNamerVehicle(key)
    end
    function car:getZombieType() return self:getScript():getZombieType() end
    function car:getFirstZombieType() return self:getScript():getFirstZombieType() end
    function car:getRandomZombieType() return self:getScript():getRandomZombieType() end
    function car:hasZombieType(outfit) return self:getScript():hasZombieType(outfit) end
    function car:checkForSpecialMatchOne(name,a,b) return contains(a,name) or contains(b,name) end
    function car:checkForSpecialMatchTwo(name,a,b) return contains(a,name) and contains(b,name) end
    function car:checkZombieKeyForVehicle(actor,model)
        if not api.isPreviewZombie(actor) or not self:getScript() then return false end
        model=model or self:getScriptName()
        local look=actor:getOutfitName()
        if not look or contains(model,'Burnt') or model=='Trailer' or model=='TrailerAdvert' then return false end
        if self:hasZombieType(look) or contains(look,'Survivalist') then return true end
        if self:getZombieType() then return false end
        for _,name in ipairs({'Fire','Police','Spiffo'}) do
            if self:checkForSpecialMatchOne(name,model,look) then
                return self:checkForSpecialMatchTwo(name,model,look)
            end
        end
        local skin=self:getSkinIndex()
        local van,lights=contains(model,'VanSpecial'),contains(model,'Lights')
        if contains(model,'Ranger') or lights and skin==0 then return contains(look,'Ranger') end
        if lights and skin==1 or van and skin==0 or contains(model,'Fossoil') then return any(look,service) end
        if contains(look,'Postal') then return contains(model,'Mail') or van and skin==2 end
        if contains(model,'Mccoy') or van and skin==1 then return any(look,{'Foreman','Mccoy'}) end
        if contains(model,'Taxi') then return contains(look,'Generic') end
        if any(look,{'Cook','Security','Waiter'}) then return any(model,{'Normal','Small'}) end
        if any(look,{'Farmer','Fisherman','Hunter'}) then
            return any(model,{'Pickup','OffRoad','SUV'}) or model=='Trailer_Horsebox' or model=='Trailer_Livestock'
        end
        if contains(look,'Teacher') then return any(model,{'Normal','Small','StationWagon','SUV'}) end
        if any(look,{'Young','Student'}) and (not contains(model,'Small') or ZombRand(2)~=0) then return false end
        if any(model,{'Luxury','Modern','SUV'}) then return any(look,upscale) end
        if contains(model,'Sports') then return any(look,sports) end
        local formal=any(look,{'Classy','Doctor','Golfer','Trader'})
        if any(model,{'Small','StationWagon'}) and (formal or any(look,{'Foreman','Biker'})) then return false end
        if any(model,{'Pickup','Van'}) and formal then return false end
        if any(look,{'ConstructionWorker','Fossoil'}) then return any(model,{'Pickup','Offroad'}) end
        if contains(model,'OffRoad') then return any(look,offroad) end
        if any(look,{'Redneck','Thug','Veteran'}) then return any(model,{'Normal','Pickup','Offroad','Small'}) end
        return not contains(look,'Biker') or any(model,{'Normal','Pickup','Offroad'})
    end
    function car:keyNamerVehicle(item) BaseVehicle.keyNamerVehicle(item,self) end
    function car:createVehicleKey()
        if not state(self) or unloaded[self] or not self:getScript() then return end
        local item=InventoryItemFactory.CreateItem('Base.CarKey')
        if not item then return end
        item:setKeyId(self:getKeyId())
        self:keyNamerVehicle(item)
        local hue,sat,brightness=self:getColorHue(),self:getColorSaturation(),self:getColorValue()
        if hue and sat and brightness then
            item:setColor(Color.HSBtoRGB(hue,sat*0.5,brightness))
            item:setCustomColor(true)
        end
        return item
    end
    function car:getSpecialKeyRingChance()
        local script=self:getScript()
        local base=keyChance(self)
        return script:hasSpecialKeyRing() and math.max(base,script:getSpecialKeyRingChance()) or base
    end
    function car:tryCreateKeyRing()
        local script=self:getScript()
        local kind='Base.KeyRing'
        if script:hasSpecialKeyRing() and ZombRand(100)<self:getSpecialKeyRingChance() then
            kind=script:getRandomSpecialKeyRing()
        end
        local ring=InventoryItemFactory.CreateItem(kind)
        if ring and ring.getInventory and api.isScratchContainer(ring:getInventory()) then
            self:keyNamerVehicle(ring)
            return ring
        end
    end
    function car:tryCreateBuildingKey(def)
        if not state(self) or not api.detachedDefinition(def) or def:getKeyId()==-1 then return end
        local item=InventoryItemFactory.CreateItem('Base.Key1')
        if not item then return end
        item:setKeyId(def:getKeyId())
        local sq=def:getFreeSquareInRoom()
        if api.scratchSquare(sq) and sq:getCell()==state(self).cell then KeyNamer.nameKey(item,sq) end
        return item
    end
    function car:randomlyAddNearestBuildingKeyToContainer(inv)
        if not state(self) or not api.isScratchContainer(inv) or ZombRand(100)>=keyChance(self) then return end
        local def=AmbientStreamManager.getNearestBuilding(self.x,self.y,state(self).cell)
        local key=self:tryCreateBuildingKey(def)
        if put(inv,key) then return key end
    end
    local function bundle(v,key,mode,sq,ringAllowed)
        if not key then return end
        local ring=ringAllowed and v:tryCreateKeyRing()
        if not ring or not put(ring:getInventory(),key) then return key end
        if mode=='building' then
            local def=sq and sq:getBuildingDef()
            if def and def:getKeyId()~=-1 and ZombRand(10)~=0 then
                put(ring:getInventory(),v:tryCreateBuildingKey(def))
            end
        elseif mode=='near' then
            v:randomlyAddNearestBuildingKeyToContainer(ring:getInventory())
        end
        return ring
    end
    local function chance(v) return ZombRand(100)<keyChance(v) end
    local function glove(v)
        local part=v:getPartById('GloveBox')
        return part and part:getItemContainer()
    end
    function car:addBuildingKeyToGloveBox(sq)
        if not state(self) or not api.scratchSquare(sq) or sq:getCell()~=state(self).cell then return end
        local inv=glove(self)
        if not api.isScratchContainer(inv) then return end
        local key=self:tryCreateBuildingKey(sq:getBuildingDef())
        if key then put(inv,bundle(self,key,nil,nil,chance(self))) end
    end
    function car:addKeyToGloveBox()
        if not eligible(self) then return end
        local inv=glove(self)
        if not api.isScratchContainer(inv) then return end
        local key=self:createVehicleKey()
        local item=key and bundle(self,key,'near',nil,chance(self))
        if put(inv,item) then
            issued(self)
            if item==key then self:randomlyAddNearestBuildingKeyToContainer(inv) end
        end
    end
    function car:putKeyToWorld(sq)
        if not sameSquare(self,sq) or not api.isDropSquare(sq) then return end
        local key=self:createVehicleKey()
        local item=key and bundle(self,key,'near',nil,chance(self))
        if item and sq:AddWorldInventoryItem(item,0,0,0) then issued(self) end
    end
    function car:putKeyToContainerServer(item,sq,obj)
        if not isServer() or not state(self) or not api.scratchSquare(sq) or state(self).cell~=sq:getCell()
            or not api.isDetachedTileObject(obj) or obj:getSquare()~=sq or not sq:getObjects():contains(obj) then return end
        local inv=item and item:getContainer()
        if api.isScratchContainer(inv) and obj:getContainer()==inv and inv:contains(item) then
            GameServer.sendAddItemToContainer(inv,item)
        end
    end
    function car:putKeyToContainer(inv,sq,obj)
        if not sameSquare(self,sq) or not api.isScratchContainer(inv)
            or not api.isDetachedTileObject(obj) or obj:getContainer()~=inv or obj:getSquare()~=sq then return end
        local key=self:createVehicleKey()
        local item=key and bundle(self,key,'building',sq,chance(self))
        if put(inv,item) then
            issued(self)
            self:putKeyToContainerServer(item,sq,obj)
        end
    end
    function car:trySpawnVehicleKeyInObject(obj)
        if not api.isDetachedTileObject(obj) or not obj.getContainer then return false end
        local sq,inv=obj:getSquare(),obj:getContainer()
        if not sameSquare(self,sq) or not api.isScratchContainer(inv) or inv:isExplored()
            or inv:isShop() or inv:getCountTagRecurse(ItemTag.CAR_KEY)>0 then return false end
        for _,kind in ipairs(keyContainers) do
            if inv:getType()==kind then
                self:putKeyToContainer(inv,sq,obj)
                if not state(self).issuedKey then return false end
                local home=self:getSquare()
                if chance(self) and home then self:addBuildingKeyToGloveBox(home) end
                return true
            end
        end
        return false
    end
    local function acceptsKey(v,actor)
        return eligible(v) and api.isPreviewZombie(actor) and actor:getCell()==state(v).cell
            and actor:shouldZombieHaveKey(true) and v:checkZombieKeyForVehicle(actor)
    end
    function car:putKeyToZombie(actor)
        if not acceptsKey(self,actor) then return end
        local key=self:createVehicleKey()
        local item=key and bundle(self,key,'near',nil,chance(self))
        if put(actor:getInventory(),item) then issued(self) end
    end
    function car:trySpawnVehicleKeyOnZombie(actor)
        if not acceptsKey(self,actor) then return false end
        local key=self:createVehicleKey()
        if not key then return false end
        local special=self:getScript():hasSpecialKeyRing() and self:getSpecialKeyRingChance()>0
            and ZombRand(100)<self:getSpecialKeyRingChance()
        local item=bundle(self,key,'near',nil,special or ZombRand(2)~=0)
        actor:addItemToSpawnAtDeath(item)
        return issued(self)
    end
    function car:checkSquareForVehicleKeySpotContainer(sq)
        if not sameSquare(self,sq) or sq:isShop() or self:isBurntOrSmashed() then return false end
        local list=sq:getObjects()
        for i=0,list:size()-1 do if self:trySpawnVehicleKeyInObject(list:get(i)) then return true end end
        return false
    end
    function car:checkSquareForVehicleKeySpotZombie(sq)
        if not sameSquare(self,sq) then return false end
        local list=sq:getMovingObjects()
        for i=0,list:size()-1 do
            local actor=list:get(i)
            if api.isPreviewZombie(actor) and actor:getSquare()==sq and self:trySpawnVehicleKeyOnZombie(actor) then return true end
        end
        return false
    end
    function car:checkSquareForVehicleKeySpot(sq,crashed)
        if not sq then return false end
        if not crashed and self:checkSquareForVehicleKeySpotContainer(sq) then return true end
        return self:checkSquareForVehicleKeySpotZombie(sq)
    end
    function car:addKeyToSquare2(sq,x,crashed)
        if not sameSquare(self,sq) then return false end
        local cell,z=state(self).cell,self:getZi()
        local step=ZombRand(100)<50 and 1 or -1
        for i=-10,9 do
            local square=cell:getGridSquare(x,sq:getY()+i*step,z)
            if square and self:checkSquareForVehicleKeySpot(square,crashed) then return true end
        end
        return false
    end
    function car:addKeyToSquare(sq,crashed)
        if not sameSquare(self,sq) then return false end
        for pass=1,3 do
            local step=ZombRand(2)==0 and 1 or -1
            for i=-10,9 do
                if self:addKeyToSquare2(sq,sq:getX()+i*step,crashed) then return true end
            end
        end
        local p=state(self)
        if p.attemptedKeyDrop then return false end
        p.attemptedKeyDrop=true
        if chance(self) then
            for i=1,100 do
                local x,y=sq:getX()-10+ZombRand(20),sq:getY()-10+ZombRand(20)
                local target=p.cell:getGridSquare(x,y,self:getZi())
                if target and not target:isSolid() and not target:isSolidTrans() and not target:HasTree() then
                    self:putKeyToWorld(target)
                    return p.issuedKey==true
                end
            end
        end
        return false
    end
    function car:isInTrafficJam()
        local sq=self:getSquare()
        if not sq or not state(self) then return false end
        local grid=api.terrainGrid(state(self).cell)
        local zone=grid and grid:getVehicleZoneAt(sq:getX(),sq:getY(),sq:getZ())
        local name=zone and zone.name
        return name~=nil and (contains(name,'trafficjam') or contains(name,'burnt'))
    end
    function car:checkIfGoodVehicleForKey() return not contains(self:getScriptName(),'Burnt') end
    local function newVehicle(v)
        return not v:isPreviouslyEntered() and not v:isPreviouslyMoved() and not v:isHotwired() and not v:isBurnt()
    end
    function car:addKeyToWorld(crashed)
        if not eligible(self) or not newVehicle(self) or not self:checkIfGoodVehicleForKey() then return end
        local name=self:getScriptName()
        if name=='Trailer' or name=='TrailerAdvert' then return end
        if not contains(name,'Smashed') and self:haveOneDoorUnlocked() then
            if chance(self) then
                local key=self:createVehicleKey()
                if key and not self:getCurrentKey() then
                    self:setCurrentKey(key)
                    if self:getCurrentKey()==key then issued(self) end
                end
                return
            end
            if chance(self) then self:addKeyToGloveBox() return end
        end
        self:addKeyToSquare(self:getSquare(),crashed or self:isInTrafficJam() or self:isBurntOrSmashed())
    end
    function car:trySpawnKey(crashed)
        if isClient() or not eligible(self) or self:getScript():neverSpawnKey() then return end
        local option=getSandboxOptions():getOptionByName('VehicleEasyUse')
        if option and option:getValue() then self:addKeyToGloveBox()
        elseif newVehicle(self) then
            local name=self:getVehicleType()
            local kind=name and VehicleType.getTypeFromName(name)
            if ZombRand(100)<=(kind and kind:getChanceToSpawnKey() or 70) then self:addKeyToWorld(crashed) end
        end
    end
end
function car:getController() return self.physics end
function car:getEmitter()
    if not self.emitter then self.emitter=DummySoundEmitter.new() end
    return self.emitter
end
function car:playSoundImpl(name,parent) return self:getEmitter():playSoundImpl(name,parent) end
function car:getCurrentKey()
    local s=state(self)
    if s and s.ignition and not s.ignition:getItems():isEmpty() then
        return s.ignition:getItems():get(0)
    end
end
function car:isKeysInIgnition()
    if state(self) then return self:getCurrentKey()~=nil end
    return self.keysInIgnition==true
end
function car:setCurrentKey(item)
    local s=state(self)
    if not s or not api.editablePreview(item) or item:getContainer() then return end
    s.ignition=s.ignition or ItemContainer.new(0,'ignitionSwitch',nil,nil)
    if s.ignition:AddItem(item) then self.keysInIgnition=true end
end
function car:setKeysInIgnition(value)
    -- The stock client alone performs the key-ring transfer.
    if state(self) and self:getDriver() then self:setAlarmed(false) end
end
function api.animalTrailer(a) return trailers[a] end
BaseVehicle=BaseVehicle or {}
function BaseVehicle.new(cell)
    if not api.scratchCell(cell) then return end
    local v=api.tagScriptView(setmetatable({id=-1,script='Base.PickUpTruck',x=0,y=0,z=0,
        seats={{}},speed=0,skin=0,keyId=ZombRand(100000000),rust=ZombRand(2),
        lights={},initialMass=0,maxSpeed=0},car),'BaseVehicle')
    previews[v]={cell=cell,animals=ArrayList.new(),total=0}
    v.parts=setmetatable({owner=v,byName={}},parts)
    loadSignals(v)
    return v
end
do
    local function point(p,i,out)
        if i<0 or i>3 then return end
        out.x,out.y=p['x'..(i+1)],p['y'..(i+1)]
        return out
    end
    local function projection(poly,nx,ny,p)
        local lo,hi=math.huge,-math.huge
        for i=0,3 do
            point(poly,i,p)
            local dot=float(float(p.x*nx)+float(p.y*ny))
            lo,hi=math.min(lo,dot),math.max(hi,dot)
        end
        return lo,hi
    end
    PolyPolyIntersect={}
    function PolyPolyIntersect.intersects(a,b)
        local p,q={},{}
        for _,poly in ipairs({a,b}) do
            for i=0,3 do
                point(poly,i,p)
                point(poly,(i+1)%4,q)
                local nx,ny=float(q.y-p.y),float(p.x-q.x)
                local l1,h1=projection(a,nx,ny,p)
                local l2,h2=projection(b,nx,ny,p)
                if h1<l2 or h2<l1 then return false end
            end
        end
        return true
    end
    function car:notKillCrops()
        local script=self:getScript()
        return script~=nil and script:notKillCrops()
    end
    function api.previewCar(v) return state(v)~=nil end
    function car:setKeyId(code)
        local p=state(self)
        if p and not p.retired and type(code)=='number' and code%1==0 and code>=-2147483648 and code<=2147483647 then
            self.keyId=code
        end
    end
    function car:transmitBlood()
        if state(self) and isServer() then changed(self,4096) end
    end
    function car:setBloodIntensity(key,amount)
        if not state(self) or type(key)~='string' or type(amount)~='number' or amount~=amount then return end
        local n=math.floor(float(math.min(1,math.max(0,float(amount)))*100))
        self.stains=self.stains or {}
        if self.stains[key]~=n then
            self.stains[key]=n
            self:transmitBlood()
        end
    end
    function car:setSmashed(location,flipped)
        local p=state(self)
        if not p or p.retired or p.initializing or p.unloaded or unloaded[self] or self.removedFromWorld
            or not p.animals:isEmpty() or self:hasPassenger() or self:getTowingPartner()
            or not api.scratchSquare(self:getSquare()) or type(location)~='string' then return self end
        local rules=SmashedCarDefinitions and SmashedCarDefinitions.cars
        local rule=rules and rules[self:getScriptName()]
        local name=rule and rule[location:lower()]
        local script=name and getScriptManager():getVehicle(name)
        if not script then return self end
        local nextCar=BaseVehicle.new(p.cell)
        if not nextCar then return self end
        nextCar:setScriptName(script:getFullName())
        nextCar:setScript()
        local skin=rule.skin
        if skin==nil or skin==-1 then skin=self:getSkinIndex() end
        nextCar:setSkinIndex(skin)
        nextCar:setX(self:getX())
        nextCar:setY(self:getY())
        nextCar:setZ(self:getZ())
        nextCar:setDir(self:getDir())
        if flipped then
            local y,z=math.rad(self:getAngleY())/2,float(math.pi)/2
            local sy,cy,sz,cz=math.sin(y),math.cos(y),math.sin(z),math.cos(z)
            nextCar.pose={float(sy*sz),float(sy*cz),float(cy*sz),float(cy*cz)}
        elseif self.pose then
            nextCar.pose={self.pose[1],self.pose[2],self.pose[3],self.pose[4]}
        end
        nextCar.savedPhysicsZ,nextCar.physicsHeight=self.savedPhysicsZ,self.physicsHeight
        local key=self:getKeyId()
        self:permanentlyRemove()
        if not p.retired then return self end
        if IsoChunk.doSpawnedVehiclesInInvalidPosition(nextCar) then
            nextCar:addToWorld()
            if nextCar.addedToWorld then VehiclesDB2.instance:addVehicle(nextCar)
            else IsoChunk.removeFromCheckedVehicles(nextCar) end
        end
        nextCar:setGeneralPartCondition(float(0.5),60)
        local engine,glove=nextCar:getPartById('Engine'),nextCar:getPartById('GloveBox')
        if engine then engine:setCondition(0) end
        if glove then glove:setInventoryItem(nil) glove:setCondition(0) end
        nextCar:getVehicleEngine():setSmashed()
        nextCar:setKeyId(key)
        return nextCar
    end
    do
        local function mobile(o)
            return api.isPreviewActor(o) or api.isDetachedAnimal(o) or api.isPreviewBody(o)
                or api.previewCar(o) or o.getMovingSquare~=nil
        end
        function car:getObjectX(o) return mobile(o) and o:getX() or o:getSquare():getX()+0.5 end
        function car:getObjectY(o) return mobile(o) and o:getY() or o:getSquare():getY()+0.5 end
        -- Server contact impulses wake the controller and participate in
        -- rest detection. Only the dedicated release path drains the queue.
        do
        local impulse,free,recycled={},{},setmetatable({},{__mode='k'})
        local mt={__index=impulse,__metatable=false}
        function impulse.new()
            return setmetatable({impulse=Vector3f.new(),relPos=Vector3f.new(),enable=false,applied=false},mt)
        end
        function impulse.alloc()
            local row=table.remove(free) or impulse.new()
            recycled[row]=nil
            return row
        end
        function impulse:release()
            if not recycled[self] and #free<2048 then
                recycled[self]=true
                free[#free+1]=self
            end
        end
        local function active(v)
            local s=state(v)
            return s and api.scratchCell(s.cell) and api.soundPreviewVehicle(v,s.cell) and s.cell
        end
        local function contact(v,obj)
            local cell=active(v)
            if not cell or not obj or not obj.getSquare then return end
            local sq=obj:getSquare()
            if not api.scratchSquare(sq) or sq:getCell()~=cell then return end
            if not api.isDetachedTileObject(obj) and not api.isPreviewActor(obj) and
                not api.isPreviewBody(obj) and not api.isDetachedAnimal(obj) and not api.soundPreviewVehicle(obj,cell) then return end
            return v:getObjectX(obj),v:getObjectY(obj)
        end
        local function scaled(out,x,y,z,mul)
            out:set(x,y,z)
            local length=out:length()
            if length>0 then out:mul(float(1/length)):mul(float(mul)) end
        end
        local function enqueue(v,row,x,y,z)
            row.relPos:set(x-v:getX(),z-v:getZ(),y-v:getY())
            if not v.impulsesFromHitObjects then v.impulsesFromHitObjects=ArrayList.new() end
            v.impulsesFromHitObjects:add(row)
            v:setPhysicsActive(true)
        end
        function car:applyImpulseFromHitObject(obj,mul)
            local x,y=contact(self,obj)
            if not x or not (math.abs(mul)<math.huge) then return end
            local row=impulse.alloc()
            scaled(row.impulse,self:getX()-x,0,self:getY()-y,mul)
            enqueue(self,row,x,y,self:getZ())
        end
        function car:applyImpulseFromHitPlant(obj,mul)
            local x,y=contact(self,obj)
            if not x or not self:getScript() then return end
            local mass=self:getFudgedMass()
            if not mass or not (math.abs(mul)<math.huge) then return end
            local row=impulse.alloc()
            self:getLinearVelocity(row.impulse):mul(float(-float(mul)*mass))
            enqueue(self,row,x,y,self:getZ())
        end
        function car:applyImpulseGeneric(x,y,z,dx,dy,dz,strength)
            if not active(self) then return end
            for _,value in ipairs({x,y,z,dx,dy,dz,strength}) do
                if not (math.abs(value)<math.huge) then return end
            end
            local row=impulse.alloc()
            scaled(row.impulse,dx,dz,dy,strength)
            enqueue(self,row,x,y,z)
        end
        function car:applyAccumulatedImpulsesFromHitObjectsToPhysics()
            local list=self.impulsesFromHitObjects
            if not state(self) or not list then return end
            for i=0,list:size()-1 do
                local entry=list:get(i)
                entry.enable=false
                entry:release()
            end
            list:clear()
        end
        function car:addImpulse(force,point)
            if not active(self) then return end
            local row=self.impulseFromServer
            if not row or recycled[row] then row=impulse.alloc() self.impulseFromServer=row end
            if not row.enable then
                row.enable=true
                row.impulse:set(force)
                row.relPos:set(point)
            elseif row.impulse:length()<force:length() then
                row.impulse:set(force)
                row.relPos:set(point)
                row.enable=false
                row:release()
                self.impulseFromServer=nil
            end
        end
        local function towingRoot(v)
            local seen={}
            local cell=active(v)
            if not cell then return end
            while v and not seen[v] and active(v)==cell do
                local tow=v:getVehicleTowedBy()
                if not tow or tow==v then return v end
                seen[v],v=true,tow
            end
        end
        function car:shouldCollideWithCharacters()
            local v=towingRoot(self)
            if not v then return false end
            return v:getSpeed2D()>(v:isEngineRunning() and float(0.05) or 1)
        end
        function car:shouldCollideWithObjects()
            local v=towingRoot(self)
            return v~=nil and v:isEngineRunning()
        end
        function car:saveChange(change,args,output)
            local cell=active(self)
            if not cell or change~=IsoObjectChange.VEHICLE_HIT_OBJECT then return end
            local subject=args and args.object
            if not contact(self,subject) then subject=self end
            local b=output.bb or output
            b:putFloat(self:getCurrentSpeedKmHour())
            b:putInt(subject:getXi())
            b:putInt(subject:getYi())
            b:putInt(subject:getZi())
        end
        function car:sendObjectChange(change,...)
            if active(self) and change==IsoObjectChange.VEHICLE_HIT_OBJECT and isServer() then
                GameServer.sendObjectChange(self,change,...)
            end
        end
        end
        local function collision(self,radius,out,x,y,nx,ny,actor)
            if not state(self) or not self:getController() or radius<0 then return end
            local spec=self:getScript()
            if not spec then return end
            local ext,c=spec:getExtents(),spec:getCenterOfMassOffset()
            local w,h=float(ext.x/2),float(ext.z/2)
            local bound=float(float(math.max(w,h)+radius)+1)
            local dx,dy=float(x-self:getX()),float(y-self:getY())
            local d=float(float(dx*dx)+float(dy*dy))
            if actor and float(math.sqrt(d))>bound or not actor and d>float(bound*bound) then return end
            local q=self:getLocalPos(nx,ny,0,Vector3f.new())
            local left,right,top,bottom=float(c.x-w),float(c.x+w),float(c.z-h),float(c.z+h)
            local vx,vz=0,0
            local epsilon=float(0.015)
            if q.x>left and q.x<right and q.z>top and q.z<bottom then
                local a,b,e,f=float(q.x-left),float(right-q.x),float(q.z-top),float(bottom-q.z)
                if a<b and a<e and a<f then vx,vz=float(float(left-radius)-epsilon),q.z
                elseif b<a and b<e and b<f then vx,vz=float(float(right+radius)+epsilon),q.z
                elseif e<a and e<b and e<f then vx,vz=q.x,float(float(top-radius)-epsilon)
                elseif f<a and f<b and f<e then vx,vz=q.x,float(float(bottom+radius)+epsilon) end
            else
                local px,pz=math.max(left,math.min(right,q.x)),math.max(top,math.min(bottom,q.z))
                local ux,uz=float(q.x-px),float(q.z-pz)
                local squared=float(float(ux*ux)+float(uz*uz))
                if squared>=float(radius*radius) then return end
                if ux==0 and uz==0 then return out:set(-1,-1) end
                local length=float(math.sqrt(squared))
                local pad=float(radius+epsilon)
                vx,vz=float(px+float(float(ux/length)*pad)),float(pz+float(float(uz/length)*pad))
            end
            local transform=self:getWorldTransform(BaseVehicle.allocTransform())
            transform.origin:set(0)
            q:set(vx,0,vz)
            transform:transform(q)
            BaseVehicle.releaseTransform(transform)
            self.collideX,self.collideY=float(q.x+self:getX()),float(q.z+self:getY())
            return out:set(self.collideX,self.collideY)
        end
        function car:testCollisionWithCharacter(actor,radius,out)
            if not api.isPreviewActor(actor) or not api.soundPreviewVehicle(self,actor:getCell()) then return end
            return collision(self,float(radius),out,actor:getX(),actor:getY(),actor:getNextX(),actor:getNextY(),true)
        end
        function car:testCollisionWithObject(o,radius,out)
            local sq=o:getSquare()
            if not api.scratchSquare(sq) or not api.soundPreviewVehicle(self,sq:getCell()) then return end
            local x,y=self:getObjectX(o),self:getObjectY(o)
            return collision(self,float(radius),out,x,y,x,y,false)
        end
    end
    do
        local checked=setmetatable({},{__mode='k'})
        local floor,ceil=math.floor,math.ceil
        local function boxMove(v,box,other,horizontal)
            local lo,hi,low,high='minX','maxX','minY','maxY'
            if not horizontal then lo,hi,low,high=low,high,lo,hi end
            if box[low]>=other[high] or box[high]<=other[low] then return false end
            local delta=float(other[lo]-box[hi])
            if delta>0 then delta=-delta
            else
                delta=float(box[lo]-other[hi])
                if delta<=0 then return false end
            end
            if horizontal then v:setX(v:getX()+delta) else v:setY(v:getY()+delta) end
            box[lo],box[hi]=float(box[lo]+delta),float(box[hi]+delta)
            return true
        end
        function api.installZonePlacement(ch,cls)
            function cls.addFromCheckedVehicles(v)
                if state(v) then checked[v]=true end
            end
            function cls.removeFromCheckedVehicles(v) checked[v]=nil end
            function cls.Reset() checked=setmetatable({},{__mode='k'}) end
            function cls.doSpawnedVehiclesInInvalidPosition(v)
                local s=state(v)
                if not s or s.unloaded or not v:getScript() then return false end
                local x,y,z=floor(v:getX()),floor(v:getY()),floor(v:getZ())
                local sq=s.cell:getGridSquare(x,y,z)
                if not sq then return false end
                local grid=api.terrainGrid(s.cell)
                if not sq:isOutside() and not (grid and grid:getVehicleZoneAt(x,y,z)) then return false end
                for other in pairs(checked) do
                    local peer=state(other)
                    if peer and peer.cell==s.cell and not peer.unloaded and other:testCollisionWithVehicle(v) then
                        return false
                    end
                end
                cls.addFromCheckedVehicles(v)
                return true
            end
            function ch:isGoodVehiclePos(v)
                local s=state(v)
                if not s or s.cell~=api.vehicleChunkCell(self) then return false end
                local x,y,z=v:getX(),v:getY(),floor(v:getZ())
                local left,top=math.modf((floor(x)-4)/8)-1,math.modf((floor(y)-4)/8)-1
                for cy=top,ceil(float(y+4)/8) do
                    for cx=left,ceil(float(x+4)/8) do
                        local near=s.cell:getChunkForGridSquare(cx*8,cy*8,0)
                        local list=near and near.vehicles
                        for i=0,(list and list:size() or 0)-1 do
                            local other=list:get(i)
                            if floor(other:getZ())==z and v:testCollisionWithVehicle(other) then return false end
                        end
                    end
                end
                return true
            end
            function ch:fixVehiclePos(v,area)
                area=area or self
                local s=state(v)
                if not s or api.vehicleChunkCell(area)~=s.cell or not v:getScript() then return false end
                local box,dir,moved=v:getMinMaxPosition(),v:getDir(),false
                if not box then return false end
                local horizontal=dir==IsoDirections.E or dir==IsoDirections.W
                for i=0,area.vehicles:size()-1 do
                    local other=area.vehicles:get(i)
                    local bounds=other:getScript() and other:getMinMaxPosition()
                    if bounds and boxMove(v,box,bounds,horizontal) then moved=true end
                end
                return moved
            end
            function ch:checkVehiclePos(v,area)
                area=area or self
                local s=state(v)
                if not s or api.vehicleChunkCell(area)~=s.cell or not v:getScript() then return end
                self:fixVehiclePos(v,area)
                local ext,dir=v:getScript():getExtents(),v:getDir()
                local horizontal=dir==IsoDirections.E or dir==IsoDirections.W
                if not horizontal and dir~=IsoDirections.N and dir~=IsoDirections.S then return end
                local radius=horizontal and ext.x or ext.z
                for step=-1,1,2 do
                    local x,y=v:getX(),v:getY()
                    local localPos=horizontal and x-area.wx*8 or y-area.wy*8
                    if (step<0 and localPos<radius) or (step>0 and localPos>8-radius) then
                        if horizontal then x=x+radius*step else y=y+radius*step end
                        local sq=s.cell:getGridSquare(x,y,v:getZ())
                        if not sq then return end
                        self:fixVehiclePos(v,sq:getChunk())
                    end
                end
            end
            do
                local dirs=IsoDirections
                local pi=float(math.pi)
                local function option(name)
                    return getSandboxOptions():getOptionByName(name):getValue()
                end
                local function owned(self,zone)
                    local cell=api.terrainCell(self)
                    if cell and zone and api.definitionGrid(zone)==api.terrainGrid(cell) and
                        api.terrainOwner(api.definitionGrid(zone))==cell then return cell end
                end
                local function tile(self,x,y)
                    local sq=self:getGridSquare(math.floor(x)-self.wx*8,math.floor(y)-self.wy*8,0)
                    if api.scratchSquare(sq) and sq:getChunk()==self then return sq end
                end
                local function begin(self,zone,name,jam,line)
                    local cell=owned(self,zone)
                    if not cell then return nil,'invalid' end
                    local kind=VehicleType.getRandomVehicleType(jam and line and name..'W' or name)
                    if not kind then return nil,'absent' end
                    if not line or jam then
                        local rate,chance=option('CarSpawnRate'),jam and 80 or kind.spawnRate
                        if not jam then
                            if rate==2 then chance=math.ceil(float(chance/10))
                            elseif rate==3 then chance=math.ceil(float(chance/1.5))
                            elseif rate==5 then chance=2 end
                        end
                        if SystemDisabler.doVehiclesEverywhere or DebugOptions.instance.vehicleSpawnEverywhere:getValue()
                            or not jam and kind.forceSpawn then chance=100 end
                        if ZombRand(100)>chance then return end
                    end
                    local v=BaseVehicle.new(cell)
                    v:setZone(jam and 'TrafficJam' or name)
                    v:setVehicleType(kind.name)
                    if not jam and kind.isSpecialCar then v:setDoColor(false) end
                    if not self:RandomizeModel(v,zone,name,kind) then return nil,'invalid' end
                    if not jam then
                        local odds=({-1,3,8,15,25,50})[option('CarAlarm')] or 15
                        local model=v:getScriptName():lower()
                        if ZombRand(100)<odds and (line or not model:find('burnt',1,true) and not model:find('smashed',1,true)) then
                            v:setAlarmed(true)
                        end
                    end
                    return v,kind
                end
                local function rotate(v,angle)
                    if angle>math.pi*2 then angle=float(angle-2*math.pi) end
                    local half=float(angle/2)
                    v.pose={0,float(math.sin(half)),0,float(math.cos(half))}
                end
                local function limit(pos,origin)
                    return math.min(float(origin+1-float(0.005)),math.max(float(origin+float(0.005)),float(pos)))
                end
                local function position(v,sq,x,y)
                    v:setX(x) v:setY(y) v:setZ(sq:getZ())
                end
                local function stage(self,v)
                    if self.vehicles:size()>=256 or not cls.doSpawnedVehiclesInInvalidPosition(v) then return end
                    self.vehicles:add(v)
                end
                local function parked(self,v,kind,sq,x,y,angle)
                    rotate(v,kind.randomAngle and ZombRandFloat(0,float(2*math.pi)) or angle)
                    position(v,sq,limit(x,sq:getX()),limit(y,sq:getY()))
                    local rust=float(100-math.min(float(kind.baseVehicleQuality*120),100))
                    v:setRust(ZombRand(100)<rust and 1 or 0)
                    stage(self,v)
                end
                -- Enter the first stall on the positive side of the chunk boundary.
                local function first(base,origin,offset,step)
                    local n=base-origin+offset
                    if n<0 then n=n%step end
                    return origin+n
                end
                function ch:AddVehicles_OnZone(zone,name)
                    if not owned(self,zone) then return end
                    local dir=zone.dir or ((zone.w==4 or zone.w==5 or zone.w==6)
                        and (zone.h<=3 or zone.h>=6) and dirs.W or dirs.N)
                    local vertical=dir==dirs.N or dir==dirs.S
                    local w,h=vertical and 3 or 5,vertical and 5 or 3
                    local left,top=self.wx*8,self.wy*8
                    local y=first(zone.y,top,h/2,h)
                    if y>=top+8 or y>=zone.y+zone.h then return end
                    local x=first(zone.x,left,w/2,w)
                    while x<left+8 and x<zone.x+zone.w do
                        local sq=tile(self,x,y)
                        if sq then
                            local v,kind=begin(self,zone,name,false,false)
                            if not v and kind then return end
                            if v then
                                if zone:isFaceDirection() then v:setDir(dir)
                                elseif vertical then v:setDir(ZombRand(2)==0 and dirs.N or dirs.S)
                                else v:setDir(ZombRand(2)==0 and dirs.W or dirs.E) end
                                local half=float(v:getScript():getExtents().z/2)
                                local sx,sy=sq:getX(),sq:getY()
                                local vx,vy=sx+0.5,sy+0.5
                                if dir==dirs.N then
                                    vy=float(zone.y+half+0.5)
                                    if vy>=sy+1 then sq=tile(self,sx,sy+1) or sq end
                                elseif dir==dirs.S then
                                    vy=float(zone.y+zone.h-half-0.5)
                                    if vy<sy then sq=tile(self,sx,sy-1) or sq end
                                elseif dir==dirs.W then
                                    vx=float(zone.x+half+0.5)
                                    if vx>=sx+1 then sq=tile(self,sx+1,sy) or sq end
                                elseif dir==dirs.E then
                                    vx=float(zone.x+zone.w-half-0.5)
                                    if vx<sx then sq=tile(self,sx-1,sy) or sq end
                                end
                                parked(self,v,kind,sq,vx,vy,float(v:getDir():toAngle()+pi))
                                if kind.chanceOfOverCar>0 and ZombRand(100)<=kind.chanceOfOverCar then
                                    self:spawnVehicleRandomAngle(sq,zone,name)
                                end
                            end
                        end
                        x=x+w
                    end
                end
                local function orient(v,delta)
                    local unit=Vector2.new():set(delta.x,delta.y)
                    unit:normalize()
                    v:setDir(dirs.fromAngle(unit))
                    return unit:getDirectionNeg()
                end
                local function segments(self,zone,visit)
                    if not owned(self,zone) or not zone:isPolyline() then return end
                    local points=zone.points
                    if points:size()>8192 or points:size()%2~=0 then return end
                    local delta=Vector2.new()
                    local walked,total=0,zone:getPolylineLength()
                    if total<=0 or total>131072 then return end
                    for i=0,points:size()-4,2 do
                        local x,y=points:get(i),points:get(i+1)
                        delta:set(points:get(i+2)-x,points:get(i+3)-y)
                        local len=delta:getLength()
                        if len>0 and visit(x,y,delta,len,walked,total)==false then return end
                        walked=float(walked+len)
                    end
                end
                function ch:AddVehicles_OnZonePolyline(zone,name)
                    segments(self,zone,function(x,y,delta,len)
                        local d=2.5
                        while d<len do
                            local vx=float(x+float(float(delta.x/len)*d))
                            local vy=float(y+float(float(delta.y/len)*d))
                            local sq=tile(self,vx,vy)
                            if sq then
                                local v,kind=begin(self,zone,name,false,true)
                                if not v then return false end
                                parked(self,v,kind,sq,vx,vy,orient(v,delta))
                            end
                            d=d+5
                        end
                    end)
                end
                local function jamSkin(v)
                    local count=v:getSkinCount()
                    if count>0 then v:setSkinIndex(count>1 and ZombRand(count-1) or 0) end
                end
                local function jams(self,zone,name,dir)
                    if not owned(self,zone) then return end
                    local vertical=dir==dirs.S or dir==dirs.N
                    local w,h=vertical and 3 or 6,vertical and 6 or 3
                    local left,top=self.wx*8,self.wy*8
                    local y=first(zone.y,top,math.floor(h/2),h)
                    local start=first(zone.x,left,math.floor(w/2),w)
                    while y<top+8 and y<zone.y+zone.h do
                        local x=start
                        while x<left+8 and x<zone.x+zone.w do
                            local sq=tile(self,x,y)
                            if sq then
                                local v,kind=begin(self,zone,name,true,false)
                                if not v and kind=='absent' then break end
                                if not v and kind=='invalid' then return end
                                if v then
                                    position(v,sq,float(x+ZombRandFloat(0,1)),float(y+ZombRandFloat(0,1)))
                                    if self:isGoodVehiclePos(v) then
                                        jamSkin(v)
                                        v:setDir(dir)
                                        local dist
                                        if dir==dirs.W then dist=zone.x+zone.w-x
                                        elseif dir==dirs.E then dist=zone.x-x
                                        elseif dir==dirs.N then dist=zone.y+zone.h-y
                                        else dist=zone.y-y end
                                        local spread=math.min(2,float(math.abs(dist)/20))
                                        local turn=spread>0 and ZombRandFloat(0,spread) or 0
                                        rotate(v,float(float(dir:toAngle()+pi)-0.25+turn))
                                        stage(self,v)
                                    end
                                end
                            end
                            x=x+w+ZombRand(1)
                        end
                        y=y+h+(vertical and ZombRand(-1,1) or ZombRand(1))
                    end
                end
                for _,direction in ipairs({'W','E','N','S'}) do
                    local dir=dirs[direction]
                    ch['AddVehicles_TrafficJam_'..direction]=function(self,zone,name)
                        jams(self,zone,name,dir)
                    end
                end
                function ch:TryAddVehicle_TrafficJam(zone,name,x,y,delta,along,total)
                    if total<=0 or not owned(self,zone) then return end
                    local sq=tile(self,x,y)
                    if not sq then return end
                    local v=begin(self,zone,name,true,true)
                    if not v then return end
                    position(v,sq,x,y)
                    local angle=orient(v,delta)
                    local spread=float(90*float(along/total))
                    if spread>0 then angle=float(angle+float(ZombRandFloat(-spread,spread)*float(math.pi/180))) end
                    rotate(v,angle)
                    if self:isGoodVehiclePos(v) then jamSkin(v) stage(self,v) end
                end
                function ch:AddVehicles_TrafficJam_Polyline(zone,name)
                    if (zone.polylineWidth or 0)>256 then return end
                    local half=float((zone.polylineWidth or 0)/2)
                    segments(self,zone,function(x,y,delta,len,walked,total)
                        local perp=Vector2.new():set(delta.x,delta.y)
                        perp:tangent()
                        perp:normalize()
                        local dx,dy=float(delta.x/len),float(delta.y/len)
                        local function place(distance,lateral)
                            local vx=float(float(x+float(dx*distance))+float(perp.x*lateral))
                            local vy=float(float(y+float(dy*distance))+float(perp.y*lateral))
                            self:TryAddVehicle_TrafficJam(zone,name,vx,vy,delta,float(walked+distance),total)
                        end
                        local function jitter(d,range)
                            return math.max(3,math.min(float(len-3),float(d+ZombRandFloat(-range,range))))
                        end
                        local d=3
                        while d<=len-3 do
                            place(jitter(d,1),ZombRandFloat(-1,1))
                            for lane=2,half-1.5,2 do
                                for side=1,-1,-2 do
                                    local shift=float(lane+ZombRandFloat(-1,1))
                                    if shift+1.5<=half then place(jitter(d,2),side*shift) end
                                end
                            end
                            d=d+6+ZombRand(-1,1)
                        end
                    end)
                end
                function ch:addRandomCarCrash(zone,addToWorld)
                    if owned(self,zone) and self.vehicles:isEmpty() and zone:getType()=='Nav' then
                        RandomizedVehicleStoryBase.doRandomStory(zone,self,false)
                    end
                end
                local function dispatch(self,zone,traffic)
                    local name=zone.name~='' and zone.name or zone.type
                    if type(name)~='string' then return end
                    local key=name:lower()
                    if key:find('trafficjam',1,true) then
                        if not traffic then return end
                        local random=key:sub(1,1)=='r'
                        if random then name=name:gsub('rtraffic','traffic',1) key=key:sub(2) end
                        if key=='trafficjam' and zone:isPolyline() then
                            if not random or ZombRand(100)<10 then self:AddVehicles_TrafficJam_Polyline(zone,name) end
                        else
                            local dir=key:match('^trafficjam([wens])$')
                            if dir and (not random or ZombRand(100)<10) then
                                self['AddVehicles_TrafficJam_'..dir:upper()](self,zone,name)
                            end
                        end
                    elseif VehicleType.hasTypeForZone(name) then
                        if zone:isPolyline() then self:AddVehicles_OnZonePolyline(zone,name)
                        else self:AddVehicles_OnZone(zone,name) end
                    end
                end
                function ch:AddVehicles()
                    local cell=api.terrainCell(self)
                    if not cell or isClient() or option('CarSpawnRate')==1 or not option('EnableVehicles') then return end
                    local grid=api.terrainGrid(cell)
                    if not grid or api.terrainOwner(grid)~=cell then return end
                    if VehicleType.vehicles:isEmpty() then VehicleType.init() end
                    local meta=grid:getCellData((math.modf(self.wx/32)),(math.modf(self.wy/32)))
                    local zones=meta and meta.vehicleZones
                    local left,top=self.wx*8,self.wy*8
                    if zones then
                        local traffic=option('TrafficJam')
                        for i=0,zones:size()-1 do
                            local z=zones:get(i)
                            if owned(self,z) and z.x+z.w>=left and z.y+z.h>=top and z.x<left+8 and z.y<top+8 then
                                dispatch(self,z,traffic)
                            end
                        end
                    end
                    local chunk=grid:getChunkData(self.wx,self.wy)
                    if chunk then
                        for i=0,chunk:getZonesSize()-1 do self:addRandomCarCrash(chunk:getZone(i),false) end
                    end
                end
            end
            function ch:spawnVehicleRandomAngle(sq,zone,name)
                local cell=api.vehicleChunkCell(self)
                if not cell or not api.scratchSquare(sq) or sq:getChunk()~=self then return end
                local kind=VehicleType.getRandomVehicleType(name)
                if not kind then return end
                local north=not ((zone.w==4 or zone.w==5 or zone.w==6) and (zone.h<=3 or zone.h>=6))
                local v=BaseVehicle.new(cell)
                v:setZone(name)
                if not self:RandomizeModel(v,zone,name,kind) then return end
                local d=IsoDirections
                if north then v:setDir(ZombRand(2)==0 and d.N or d.S)
                else v:setDir(ZombRand(2)==0 and d.W or d.E) end
                local angle=ZombRandFloat(0,float(2*math.pi))/2
                v.pose={0,float(math.sin(angle)),0,float(math.cos(angle))}
                v:setX(sq:getX()+(north and 0.5 or 0))
                v:setY(sq:getY()+(north and 0 or 0.5))
                v:setZ(sq:getZ())
                if cls.doSpawnedVehiclesInInvalidPosition(v) then
                    v:addToWorld()
                    if v.addedToWorld then VehiclesDB2.instance:addVehicle(v) end
                end
            end
        end
        if api.chunkMethods and IsoChunk then api.installZonePlacement(api.chunkMethods,IsoChunk) end
    end
    do
        -- Vehicle distributions belong to the VM. They cannot enroll a vehicle
        -- in the parked fleet or give a script control over a remote vehicle.
        -- Generated by tools/vehicle_zones.py
        local fields={
            {'chanceToPartDamage','chanceToPartDamage','int',0},
            {'chanceToSpawnNormal','chanceToSpawnNormal','int',80},
            {'chanceToSpawnSpecial','chanceToSpawnSpecial','int',5},
            {'isSpecialCar','specialCar','boolean',false},
            {'isBurntCar','burntCar','boolean',false},
            {'baseVehicleQuality','baseVehicleQuality','float',1.0},
            {'chanceOfOverCar','chanceOfOverCar','int',0},
            {'randomAngle','randomAngle','boolean',false},
            {'spawnRate','spawnRate','int',16},
            {'chanceToSpawnKey','chanceToSpawnKey','int',70},
            {'chanceToSpawnBurnt','chanceToSpawnBurnt','int',0},
            {'forceSpawn','forceSpawn','boolean',false},
        }
        local types=methods()
        local defs={new=function(name,index,chance)
            return {vehicleType=name,index=math.modf(index),spawnChance=float(chance)}
        end}
        local zoneTypes,special=HashMap.new(),ArrayList.new()
        local class={vehicles=zoneTypes,specialVehicles=special,VehicleTypeDefinition=defs}
        VehicleType=class
        function class.new(name)
            local t=setmetatable({name=name,vehiclesDefinition=ArrayList.new()},types)
            for _,field in ipairs(fields) do t[field[1]]=field[4] end
            return t
        end
        function class.Reset() zoneTypes:clear() special:clear() end
        function types:getBaseVehicleQuality() return self.baseVehicleQuality end
        function types:getRandomBaseVehicleQuality()
            return ZombRandFloat(float(self.baseVehicleQuality-float(0.1)),float(self.baseVehicleQuality+float(0.1)))
        end
        function types:getChanceToSpawnKey() return self.chanceToSpawnKey end
        function types:setChanceToSpawnKey(value) self.chanceToSpawnKey=math.modf(value) end
        local function initNormal()
            local ready={}
            for zone,properties in pairs(VehicleZoneDistribution or {}) do
                local t=class.new(tostring(zone))
                local cars=t.vehiclesDefinition
                local sum=0
                for key,entry in pairs(properties.vehicles) do
                    local name=tostring(key)
                    if not getScriptManager():getVehicle(name) then
                        DebugLog.Vehicle:warn('Unknown vehicle type '..name)
                    end
                    local row=defs.new(name,entry.index or -1,entry.spawnChance or 0)
                    assert(row.spawnChance>=0 and row.spawnChance<math.huge,'invalid vehicle weight')
                    sum=float(sum+row.spawnChance)
                    cars:add(row)
                end
                if not cars:isEmpty() then
                    assert(sum>0 and sum<math.huge,'invalid vehicle distribution')
                    local factor=float(100/sum)
                    for i=0,cars:size()-1 do
                        local entry=cars:get(i)
                        entry.spawnChance=float(entry.spawnChance*factor)
                    end
                end
                for _,field in ipairs(fields) do
                    local value=properties[field[2]]
                    if value~=nil then
                        if field[3]=='int' then value=math.modf(value)
                        elseif field[3]=='float' then value=float(value)
                        else value=value==true end
                        t[field[1]]=value
                    end
                end
                ready[#ready+1]=t
            end
            class.Reset()
            for _,t in ipairs(ready) do
                zoneTypes:put(t.name,t)
                if t.isSpecialCar then special:add(t) end
            end
        end
        function class.init() initNormal() end
        function class.hasTypeForZone(name)
            if zoneTypes:isEmpty() then class.init() end
            return zoneTypes:containsKey(name:lower())
        end
        function class.getTypeFromName(name)
            if zoneTypes:isEmpty() then class.init() end
            return zoneTypes:get(name)
        end
        local function burnt()
            return zoneTypes:get(ZombRand(100)<80 and 'normalburnt' or 'specialburnt')
        end
        function class.getRandomVehicleType(name,ordinary)
            local t=class.getTypeFromName(name:lower())
            if not t then DebugLog.log('Unknown vehicle zone '..name) return nil end
            if ZombRand(100)<t.chanceToSpawnBurnt then return burnt() end
            if ordinary~=false and t.isSpecialCar and ZombRand(100)<t.chanceToSpawnNormal then
                t=zoneTypes:get('parkingstall')
            end
            if t and not t.isBurntCar and not t.isSpecialCar and ZombRand(100)<t.chanceToSpawnSpecial then
                if special:isEmpty() then return nil end
                t=special:get(ZombRand(special:size()))
            end
            if t and t.isBurntCar then return burnt() end
            return t
        end
        local function chooseModel(self,v,zone,name,t)
            local private=state(v)
            if not private or not private.animals:isEmpty() or #v.parts>0 or v:hasPassenger() then return false end
            local cars=t.vehiclesDefinition
            if cars:isEmpty() then return false end
            local threshold,total,choice=ZombRandFloat(0,100),0,nil
            for i=0,cars:size()-1 do
                choice=cars:get(i)
                total=float(total+choice.spawnChance)
                if threshold<total then break end
            end
            local script=getScriptManager():getVehicle(choice.vehicleType)
            if not script then DebugLog.log('Unknown vehicle script '..choice.vehicleType) return false end
            v:setScriptName(choice.vehicleType)
            v:setScript(choice.vehicleType)
            local index=choice.index
            if index<0 then index=v:getSkinCount()>0 and ZombRand(v:getSkinCount()) or 0 end
            v:setSkinIndex(index)
            return true
        end
        api.chooseVehicleModel=chooseModel
        if api.chunkMethods then api.chunkMethods.RandomizeModel=chooseModel end
    end
    do
        local q={}
        QuadranglesIntersection=q
        local min,max=math.min,math.max
        local epsilon=float(0.001)
        function q.det(a,b,c,d) return float(float(a*d)-float(b*c)) end
        function q.between(a,b,c)
            return min(a,b)<=c+epsilon and c<=float(max(a,b)+epsilon)
        end
        function q.intersect_1(a,b,c,d)
            return max(min(a,b),min(c,d))<=min(max(a,b),max(c,d))
        end
        local function coefficients(p,r)
            local a,b=float(p.y-r.y),float(r.x-p.x)
            return a,b,float(float(-a*p.x)-float(b*p.y))
        end
        function q.lineIntersection(u,v,w,z)
            local a,b,c=coefficients(u,v)
            local d,e,f=coefficients(w,z)
            local den=q.det(a,b,d,e)
            if den==0 then
                return q.det(a,c,d,f)==0 and q.det(b,c,e,f)==0
                    and q.intersect_1(u.x,v.x,w.x,z.x) and q.intersect_1(u.y,v.y,w.y,z.y)
            end
            local x,y=-q.det(c,b,f,e)/den,-q.det(a,c,d,f)/den
            return q.between(u.x,v.x,x) and q.between(u.y,v.y,y)
                and q.between(w.x,z.x,x) and q.between(w.y,z.y,y)
        end
        local function side(p,a,b)
            return q.det(float(a.x-p.x),float(b.x-a.x),float(a.y-p.y),float(b.y-a.y))
        end
        local function contains(p,a,b,c)
            local x,y,z=side(p,a,b),side(p,b,c),side(p,c,a)
            return min(x,y,z)>=0 or max(x,y,z)<=0
        end
        function q.IsPointInTriangle(p,a,b,c)
            if b then return contains(p,a,b,c) end
            return contains(p,a[1],a[2],a[3]) or contains(p,a[1],a[3],a[4])
        end
        function q.IsPointInQuadrilateral(p,x,u,y,v)
            local a,c={x=x,y=y},{x=u,y=v}
            return contains(p,a,{x=x,y=v},c) or contains(p,c,{x=u,y=y},a)
        end
        local function hasCorner(a,b)
            local p={}
            for _,x in ipairs({a.x,a.z}) do
                p.x=x
                for _,y in ipairs({a.y,a.w}) do
                    p.y=y
                    if q.IsPointInQuadrilateral(p,b.x,b.z,b.y,b.w) then return true end
                end
            end
            return false
        end
        function q.IsQuadranglesAreTransposed2(a,b) return hasCorner(a,b) or hasCorner(b,a) end
        function q.IsQuadranglesAreIntersected(a,b)
            if not a or not b or #a~=4 or #b~=4 then return false end
            for i=1,4 do
                for j=1,4 do
                    if q.lineIntersection(a[i],a[i%4+1],b[j],b[j%4+1]) then return true end
                end
            end
            return q.IsPointInTriangle(a[1],b) or q.IsPointInTriangle(b[1],a)
        end
        local function footprint(v)
            local script=v:getScript()
            if not script then return end
            local ext,center=script:getExtents(),script:getCenterOfMassOffset()
            local result={}
            for i=1,4 do
                local dx=(i==1 or i==4) and ext.x/2 or -ext.x/2
                local dz=i<=2 and ext.z/2 or -ext.z/2
                result[i]=v:getWorldPos(float(center.x+dx),0,float(center.z+dz))
            end
            return result
        end
        function car:testCollisionWithVehicle(other)
            return q.IsQuadranglesAreIntersected(footprint(self),footprint(other))
        end
        function car:getDir() return self.dir or IsoDirections.S end
        function car:setDir(dir) if state(self) then self.dir=dir end end
        BaseVehicle.MinMaxPosition={new=function() return {minX=0,minY=0,maxX=0,maxY=0} end}
        function car:getMinMaxPosition()
            local ext=self:getScript():getExtents()
            local dir,x,y=self:getDir(),ext.x/2,ext.z/2
            if dir==IsoDirections.N or dir==IsoDirections.S then x,y=y,x
            elseif dir~=IsoDirections.E and dir~=IsoDirections.W then return end
            local box=BaseVehicle.MinMaxPosition.new()
            box.minX,box.maxX=float(self.x-x),float(self.x+x)
            box.minY,box.maxY=float(self.y-y),float(self.y+y)
            return box
        end
    end
    do
        local maps,managers,registered={},{},setmetatable({},{__mode='kv'})
        local function storage() return setmetatable({},{__mode='k'}) end
        local ids,owners=storage(),storage()
        local function grow(t,n)
            n=math.min(n,32767)
            for i=t.capacity,n-1 do t.free[#t.free+1]=i end
            t.capacity=n
        end
        VehicleIDMap={}
        function VehicleIDMap.new()
            local map=setmetatable({},{__index=maps,__metatable=false})
            local data={free={},values={},capacity=0,epoch=0}
            ids[map]=data
            grow(data,256)
            return map
        end
        local projected=VehicleIDMap.new()
        VehicleIDMap.instance=projected
        local function data(map)
            local d=assert(ids[map],'invalid vehicle map')
            if map==projected and d.values~=byId then
                d.values,d.epoch=byId,d.epoch+1
            end
            return d
        end
        local function mutable(map)
            assert(map~=projected,'server vehicle map is read-only')
            return data(map)
        end
        function maps:allocateID()
            local t=mutable(self)
            repeat
                if #t.free==0 then
                    if t.capacity>=32767 then return -1 end
                    grow(t,t.capacity+256)
                end
                local id=table.remove(t.free)
                if t.values[id]==nil then return id end
            until false
        end
        function maps:put(id,v)
            local d=mutable(self)
            local p=state(v)
            assert(type(id)=='number' and id%1==0 and id>=0 and id<d.capacity,'invalid vehicle id')
            assert(p and not registered[v] and not d.values[id],'unknown or duplicate vehicle')
            assert(not d.cell or d.cell==p.cell,'vehicle from a different cell')
            d.cell=p.cell
            d.values[id],registered[v],v.id=v,self,id
            d.epoch=d.epoch+1
        end
        function maps:get(id) return data(self).values[id] end
        function maps:containsKey(id) return self:get(id)~=nil end
        function maps:toArrayList(out)
            local d=data(self)
            local keys={}
            for id in pairs(d.values) do keys[#keys+1]=id end
            table.sort(keys)
            for _,id in ipairs(keys) do out:add(d.values[id]) end
        end
        local function release(d,id,v)
            local tow,by=v:getVehicleTowing(),v:getVehicleTowedBy()
            if tow and tow:getVehicleTowedBy()==v then tow:setVehicleTowedBy(nil) end
            if by and by:getVehicleTowing()==v then by:setVehicleTowing(nil) end
            v:setVehicleTowing(nil)
            v:setVehicleTowedBy(nil)
            d.values[id],registered[v],v.id=nil,nil,-1
            if d.links then
                d.links[id]=nil
                for key,to in pairs(d.links) do if to==id then d.links[key]=nil end end
            end
            d.epoch=d.epoch+1
        end
        function maps:remove(id)
            local d=mutable(self)
            release(d,id,assert(d.values[id],'unknown vehicle id'))
            -- Direct put() is also allowed, so return the ID to the stack only once.
            for i,k in ipairs(d.free) do if k==id then table.remove(d.free,i) break end end
            d.free[#d.free+1]=id
        end
        function maps:Reset()
            local d=mutable(self)
            for id,v in pairs(d.values) do release(d,id,v) end
            local capacity=d.capacity
            d.capacity,d.free,d.cell=0,{},nil
            grow(d,capacity)
        end
        VehicleManager={}
        local function manager(map)
            local v=setmetatable({idToVehicle=map},{__index=managers,__metatable=false})
            local t=data(map)
            t.links={}
            owners[v]={map=map,vehicles=ArrayList.new(),epoch=-1,links=t.links}
            return v
        end
        function VehicleManager.new() return manager(VehicleIDMap.new()) end
        VehicleManager.instance=manager(projected)
        api.installVehicleMotion(car,managers,state)
        function managers:getVehicleByID(id) return owners[self].map:get(id) end
        function managers:getVehicles()
            local d=owners[self]
            local epoch=data(d.map).epoch
            if epoch~=d.epoch then
                d.vehicles:clear()
                d.map:toArrayList(d.vehicles)
                d.epoch=epoch
            end
            return d.vehicles
        end
        function managers:registerVehicle(v) owners[self].map:put(v:getId(),v) end
        function managers:unregisterVehicle(v)
            if self:getVehicleByID(v:getId())==v then owners[self].map:remove(v:getId()) end
        end
        function managers:removeFromWorld(v)
            if state(v) and self:getVehicleByID(v:getId())==v then
                self:unregisterVehicle(v)
                v.serverRemovedFromWorld=false
                if v.interpolation then v.interpolation:clearAll() end
            end
        end
        function managers:getTowedVehicleID(key) return owners[self].links[key] or -1 end
        local function owned(m,v)
            return v and state(v) and registered[v]==owners[m].map and m:getVehicleByID(v:getId())==v
        end
        function managers:attachTowing(v,w,left,right)
            if v==w or not owned(self,v) or not owned(self,w) then return end
            local links=owners[self].links
            local a,b=v:getId(),w:getId()
            if (links[a] and links[a]~=b) or links[b] or v:getVehicleTowedBy() or w:getVehicleTowedBy() then return end
            for from,to in pairs(links) do if to==a or (to==b and from~=a) then return end end
            if not v:attachmentExist(left) or not w:attachmentExist(right) then return end
            links[a]=b
            v:setVehicleTowing(w,left,right)
            w:setVehicleTowedBy(v,left,right)
        end
        function managers:detachTowing(v,w)
            local links=owners[self].links
            local function detach(a)
                if not owned(self,a) then return end
                local b=self:getVehicleByID(links[a:getId()])
                links[a:getId()]=nil
                if b and b:getVehicleTowedBy()==a then b:setVehicleTowedBy(nil) end
                if b and a:getVehicleTowing()==b then a:setVehicleTowing(nil) end
            end
            detach(v)
            detach(w)
        end
        local function id(value)
            assert(type(value)=='number' and value%1==0 and value>=0 and value<32767,'invalid vehicle id')
            return value
        end
        local function object(proto,init)
            return setmetatable(init,{__index=proto,__metatable=false})
        end
        VehicleTowingStatePacket={}
        function VehicleTowingStatePacket.new() return object(VehicleTowingStatePacket,{links={}}) end
        function VehicleTowingStatePacket:setData(source)
            local nextLinks={}
            for a,b in pairs(self.links) do nextLinks[id(a)]=id(b) end
            for a,b in pairs(owners[source] and owners[source].links or source) do nextLinks[id(a)]=id(b) end
            self.links=nextLinks
        end
        function VehicleTowingStatePacket:parse(input)
            local size=input:getInt()
            assert(size>=0 and size<=32767 and size*4<=input:remaining(),'invalid towing count')
            local links={}
            for i=1,size do
                local a,b=id(input:getShort()),id(input:getShort())
                assert(a~=b and not links[a],'duplicate towing reference')
                links[a]=b
            end
            self.links=links
        end
        function VehicleTowingStatePacket:write(output)
            local keys={}
            for a,b in pairs(self.links) do
                assert(id(a)~=id(b),'self towing')
                keys[#keys+1]=a
            end
            table.sort(keys)
            output:putInt(#keys)
            for _,a in ipairs(keys) do output:putShort(a) output:putShort(self.links[a]) end
        end
        local function resolve(m,key)
            local v=m:getVehicleByID(key)
            if owned(m,v) then return v end
        end
        function VehicleTowingStatePacket:processClient(m)
            local d=owners[m]
            if not d or d.map==projected then return end
            -- A snapshot provides IDs only. An attach record supplies the sockets.
            local pending,used={},{}
            for a,b in pairs(d.links) do pending[a]=b used[b]=a end
            for a,b in pairs(self.links) do
                if a==b or not resolve(m,a) or not resolve(m,b) or pending[b] or used[a]
                    or (pending[a] and pending[a]~=b) or (used[b] and used[b]~=a) then return end
                pending[a],used[b]=b,a
            end
            for a,b in pairs(pending) do d.links[a]=b end
        end
        local function towing(attach)
            local proto={}
            function proto.new() return object(proto,{a=-1,b=-1}) end
            function proto:set(a,b,left,right)
                self.a,self.b=a and id(a:getId()) or -1,b and id(b:getId()) or -1
                self.first,self.second=a,b
                if attach then self.left,self.right=left,right end
            end
            proto.setData=proto.set
            function proto:write(output)
                output:putShort(self.a)
                output:putShort(self.b)
                if attach then output:putUTF(self.left) output:putUTF(self.right) end
            end
            function proto:parse(input,m)
                local a,b=input:getShort(),input:getShort()
                local left,right
                if attach then left,right=input:getUTF(),input:getUTF() end
                self.a,self.b,self.left,self.right=a,b,left,right
                self.first,self.second=nil,nil
                if owners[m] then self.first,self.second=resolve(m,a),resolve(m,b) end
            end
            function proto:processClient(m)
                if not owners[m] or owners[m].map==projected then return end
                local a,b=resolve(m,self.a),resolve(m,self.b)
                if a~=self.first or b~=self.second then return end
                if not attach then m:detachTowing(a,b) return end
                if not a or not b then return end
                m:attachTowing(a,b,self.left,self.right)
            end
            return proto
        end
        VehicleTowingAttachPacket=towing(true)
        VehicleTowingDetachPacket=towing(false)
    end
    function api.soundPreviewVehicle(v,cell)
        local s=state(v)
        return s and s.cell==cell and not s.unloaded and not unloaded[v] and not v.removedFromWorld
    end
    local function intersects(self,x,y,z,shadow)
        if not state(self) or z~=self:getZi() or self.removedFromWorld or not self:getSquare() then return false end
        -- Detached vehicles need both a controller and its transformed footprint.
        local physics=self.getController and self:getController() or self.physics
        if not physics then return false end
        local p
        if shadow then p=self:initShadowPoly() else p=self:getPoly() end
        if not p then return false end
        local x1,y1=float(x+1),float(y+1)
        return PolyPolyIntersect.intersects({x1=x,y1=y,x2=x1,y2=y,x3=x1,y3=y1,x4=x,y4=y1},p)
    end
    function car:isIntersectingSquare(x,y,z)
        if y==nil then x,y,z=x:getX(),x:getY(),x:getZ() end
        return intersects(self,x,y,z,false)
    end
    function car:isIntersectingSquareWithShadow(x,y,z) return intersects(self,x,y,z,true) end
end
function car:getSquare()
    local s=state(self)
    if s and (s.unloaded or s.retired or self.removedFromWorld) then return nil end
    if s then return s.cell:getGridSquare(self:getXi(),self:getYi(),self:getZi()) end
    return projectedSquare(self)
end
for _,axis in ipairs({'x','y','z'}) do
    car['set'..axis:upper()]=function(self,value)
        if not state(self) or type(value)~='number' or not (math.abs(value)<2147483644) then return end
        self[axis]=float(value)
        local transform=state(self).transform
        if transform then
            if axis=='x' then transform.origin.x=self.x
            elseif axis=='y' then transform.origin.z=self.y
            else transform.origin.y=float(self.z*2.44949) end
        end
    end
end
function car:setScriptName(name)
    local s=state(self)
    if s and s.animals:isEmpty() and #self.parts==0
        and type(name)=='string' and name:find('.',1,true) then self.script=name end
end
function part:setItemContainer(inv)
    local v=self:getVehicle()
    if not state(v) or v:getPartById(self:getId())~=self then return end
    local old=self.inv
    if old==inv then return end
    if old and (not api.isScratchContainer(old) or not old:getItems():isEmpty()) then return end
    if inv and (not api.isScratchContainer(inv) or inv:getContainingItem()
        or inv:getVehiclePart() or inv:getParent() and inv:getParent()~=v) then return end
    if old then old:setParent(nil) old.vehiclePart,old.square=nil,nil end
    if inv then inv:setParent(v) inv.vehiclePart,inv.square=self,v:getSquare() end
    self.inv=inv
    if state(v).db and state(v).db.present then v:getParts():addToWorld() end
end
function car:setScript(name)
    local s=state(self)
    if not s or not s.animals:isEmpty() or #self.parts>0 or self:hasPassenger() then return end
    local script=getScriptManager():getVehicle(name or self.script)
    if not script then return end
    self.script=script:getFullName()
    self.initialMass,self.maxSpeed=script:getMass(),script.maxSpeed
    self.seats={}
    self.parts:setScript(script)
    for index=0,script:getPassengerCount()-1 do
        local spec=script:getPassenger(index)
        local p=self:getPartById(spec.door)
        local w=p and p:getChildWindow()
        self.seats[index+1]={door=p and p.index,window=w and w.index}
    end
end
function car:showPassenger(who)
    if type(who)=='number' then return cabin.showSeat(self,who) end
    return cabin.showActor(self,who)
end
function car:couldCrawlerAttackPassenger(actor) return cabin.crawler(self,actor) end
function car:canLightSmoke(actor) return cabin.canLight(self,actor) end
function car:isDriverGodMode() return cabin.driverMode(self) end
function car:isKeyboardControlled() return cabin.keyboard(self,IsoPlayer.players) end
function car:onAlarmStart() if state(self) then cabin.onAlarmStart(self) end end
function car:onAlarmStop() if state(self) then cabin.onAlarmStop(self) end end
function car:playSound(sound) if state(self) then cabin.sound(self,sound) end end
function car:playPassengerSound(seat,id) if state(self) then cabin.passengerSound(self,seat,id) end end
function car:playPartSound(part,player,id) if state(self) then cabin.partSound(self,part,player,id) end end
do
    local apply=car.setScript
    function car:setScript(...)
        if select('#',...)==0 then
            if state(self) then return cabin.repeatScript(self,apply) end
            return
        end
        return apply(self,...)
    end
end
function VehiclePart.new(owner)
    if not state(owner) then return end
    local value=api.tagScriptView(setmetatable({[2]=-1,owner=owner,index=-1,flags=0,
        lastUpdated=-1,compression=0,damping=0,friction=0,installer=0,specific=true},part),'VehiclePart')
    partReceivers[value]=true
    return value
end
function parts:add(p)
    if not state(self.owner) or p.owner~=self.owner or self:contains(p) then return end
    local id=p:getId()
    p.index=#self
    self[#self+1]=p
    if id and id:find('%S') and not self.byName[id] then self.byName[id]=p end
end
function parts:clear()
    if not state(self.owner) then return end
    for i=#self,1,-1 do self[i].index=-1 self[i]=nil end
    self.byName={}
end
function door:init(def)
    if state(self.part.owner) then self.part[4],self.part[5],self.part[6]=false,false,false end
end
function door:setOpen(value) if state(self.part.owner) then self.part[4]=value end end
function door:setLocked(value) if state(self.part.owner) then self.part[5]=value end end
function door:setLockBroken(value) if state(self.part.owner) then self.part[6]=value end end
function window:init(def)
    if state(self.part.owner) then self.openable,self.part[7]=def.openable,false end
end
function window:setOpen(value)
    if not state(self.part.owner) then return end
    self.part[7]=value
    self.part.owner:updateDamageOverlayLater()
end
function parts:setScript(script)
    local s=state(self.owner)
    if not s or not s.animals:isEmpty() then return end
    local old=self.byName
    -- A script change must not orphan a compartment or installed item.
    for _,p in ipairs(self) do
        local def=script and script:getPartById(p:getId())
        if not def and p.installed then return end
        if p.inv and (not def or not def.container or def.container.contentType~=nil)
            and not p.inv:getItems():isEmpty() then return end
    end
    for _,p in ipairs(self) do
        if not script or not script:getPartById(p:getId()) then p:setItemContainer(nil) end
    end
    self:clear()
    if not script then return end
    for index=0,script:getPartCount()-1 do
        local spec=script:getPart(index)
        local p=old[spec.id] or VehiclePart.new(self.owner)
        p[1],p.category,p.specific=spec.id,spec.category,spec.specificItem
        p:setScriptPart(spec)
        p:setDurability(spec:getDurability())
        p.parent,p.children,p.seat=nil,nil,nil
        self:add(p)
        local box=spec.container
        if box and box.contentType==nil then
            if not p.inv then p:setItemContainer(ItemContainer.new(0,spec.id,nil,nil)) end
            if p.inv then p.inv:setCapacity(box.capacity) end
            if box.seat and box.seat>=0 then p.seat=box.seat end
        else p:setItemContainer(nil) end
        if not spec.door then p.door=nil
        elseif not p.door then
            p.door=api.tagScriptView(setmetatable({part=p},door),'VehicleDoor')
            p.door:init(spec.door)
        end
        if spec.id=='Engine' then p.engine=p.engine or makeEngine(self.owner,p) else p.engine=nil end
        if not spec.window then p.window=nil
        elseif not p.window then
            p.window=api.tagScriptView(setmetatable({part=p,delta=0},window),'VehicleWindow')
            p.window:init(spec.window)
        else p.window.openable=spec.window.openable end
    end
    for _,p in ipairs(self) do
        local def=p:getScriptPart()
        local parent=def.parent and self.byName[def.parent]
        if parent and parent~=p then parent:addChild(p) p.parent=parent end
    end
    for _,p in ipairs(self) do p:setInventoryItem(p.installed) end
end
function car:getScriptPassenger(index)
    local script=self:getScript()
    if script and index>=0 and index<script:getPassengerCount() then return script:getPassenger(index) end
end
function car:getPassengerDoor2(index)
    local spec=self:getScriptPassenger(index)
    if spec then return self:getPartById(spec.door2) end
end
function car:transmitPartDoor(p)
    if state(self) and self.parts:contains(p) and p:getDoor() then p:setFlag(512) changed(self,512) end
end
function car:transmitPartWindow(p)
    if state(self) and self.parts:contains(p) and p:getWindow() then p:setFlag(256) changed(self,256) end
end
function car:areAllDoorsLocked()
    for i=0,self:getMaxPassengers()-1 do
        local p=self:getPassengerDoor(i)
        if p and p:getDoor() and not p:getDoor():isLocked() then return false end
    end
    return true
end
function car:setDoorLocked(p,value)
    if state(self) and p and p.owner==self and p:getDoor() then
        p:getDoor():setLocked(value)
        self:transmitPartDoor(p)
    end
end
function car:setTrunkLocked(value)
    local p=self:getPartById('TrunkDoor') or self:getPartById('DoorRear')
    if p and p[3] then self:setDoorLocked(p,value) end
end
function car:setLocked(value)
    for i=0,self:getMaxPassengers()-1 do self:setDoorLocked(self:getPassengerDoor(i),value) end
    self:setTrunkLocked(value)
end
function car:toggleLockedDoor(p,actor,value)
    if not state(self) or not p or p.owner~=self then return end
    if value and self:canLockDoor(p,actor) or not value and self:canUnlockDoor(p,actor) then
        p:getDoor():setLocked(value)
    end
end
function car:isBraking() return self.braking==true end
function car:getSqlId()
    local p=state(self)
    if p and not unloaded[self] then return p.db and p.db.id or -1 end
    return self.sqlId or -1
end
function car:getVehicleTowing() return self.towing end
function car:getVehicleTowedBy() return self.towedBy end
do
    local driver,controls,variables=methods(),methods(),methods()
    local garage=setmetatable({},{__mode='k'})
    local live=setmetatable({},{__mode='k'})
    local elapsed=0
    CarController={ClientControls={},GearInfo={},BulletVariables={}}
    function CarController.ClientControls.new()
        local c=setmetatable({},controls)
        c:reset()
        return c
    end
    function controls:reset()
        self.steering,self.forceBrake=0,0
        self.forward,self.backward,self.brake,self.shift,self.wasUsingParkingBrakes=false,false,false,false,false
    end
    function CarController.GearInfo.new(low,high,rpm)
        return {minSpeed=low,maxSpeed=high,minRpm=float(rpm)}
    end
    local gear=CarController.GearInfo.new
    CarController.gears={gear(0,25,0),gear(25,50,0.5),gear(50,1000,0.5)}
    function driver:findGear(speed)
        for _,g in ipairs(CarController.gears) do
            if speed>=g.minSpeed and speed<g.maxSpeed then return g end
        end
    end
    function CarController.BulletVariables.new()
        return setmetatable({engineForce=0,brakingForce=0,vehicleSteering=0},variables)
    end
    function variables:set(v,engine,brake,steering)
        self.vehicle,self.engineForce,self.brakingForce,self.vehicleSteering=v,float(engine),float(brake),float(steering)
        return self
    end
    function CarController.new(v)
        local s=state(v)
        if not s then return end
        local script=v:getScript()
        if not script then return end
        local z=v.savedPhysicsZ
        if not z or z~=z then
            local bottom=0
            if script:getWheelCount()>0 then
                local wheel=script:getWheel(0)
                bottom=float(script:getModelOffset().y+float(wheel:getOffset().y-wheel.radius))
            end
            local chassis=float(script:getCenterOfMassOffset().y-script:getExtents().y/2)
            local base=float(v:getZi()*3*float(0.8164967))
            z=float(base-math.min(bottom,chassis))
            if script:getWheelCount()==0 then z=math.max(z,float(base+0.1)) end
        end
        v.physicsHeight=z
        if s.transform then s.transform.origin.y=z end
        return setmetatable({vehicleObject=v,clientForce=0,engineForce=0,brakingForce=0,vehicleSteering=0,
            gas=false,reverse=false,breaking=false,atRestTimer=-1,regulatorTimer=0,isEnable=false,
            acceleratorOn=false,brakeOn=false,speed=0,clientControls=CarController.ClientControls.new(),
            engineStartingFromKeyboard=false},driver)
    end
    function driver:getClientControls() return self.clientControls end
    function driver:accelerator(apply) self.acceleratorOn=apply==true end
    function driver:brake(apply) self.brakeOn=apply==true end
    function driver:isGas() return self.gas end
    function driver:isGasR() return self.reverse end
    function driver:isBreak() return self.breaking end
    function driver:isGasPedalPressed() return self.gas or self.reverse end
    function driver:isBrakePedalPressed() return self.breaking end
    function driver:getVehicleSteering() return self.vehicleSteering end
    function car:getLinearVelocity(out) return out:set(self.velocity or 0) end
    -- Keep the six values for each wheel together. A private controller never
    -- submits them to a host vehicle, even when the two IDs happen to agree.
    function car:needPartsUpdate() return self.partsPending==true end
    function car:isMechanicUIOpen() return self.mechanicUiOpen==true end
    function car:setMechanicUIOpen(v) if state(self) then self.mechanicUiOpen=v==true end end
    function car:setForceBrake()
        if state(self) and self.physics then self.physics.clientControls.forceBrake=getTimestampMs() end
    end
    function car:onBackMoveSignalStart()
        if state(self) then self.backSignal=true changed(self,1024) end
    end
    function car:onBackMoveSignalStop()
        if state(self) then self.backSignal=false changed(self,1024) end
    end
    function car:drainBatteryUpdateHack()
        if not state(self) or self:isEngineRunning() then return end
        for _,p in ipairs(self.parts) do
            local radio,lamp=p:getDeviceData(),p:getLight()
            if radio and radio:getIsTurnedOn() or lamp and lamp:getActive() then self.parts:updatePart(p) end
        end
        if self:hasLightbar() and (self:getLightbarLightsModeObject():isEnable()
            or self:getLightbarSirenModeObject():isEnable()) then
            local battery=self:getBattery()
            if battery then self.parts:updatePart(battery) end
        end
    end
    local function center(v)
        return math.modf(math.floor(v:getX())/8),math.modf(math.floor(v:getY())/8)
    end
    function car:isNullChunk(x,y)
        local s=state(self)
        if not s then return true end
        local grid=api.terrainGrid(s.cell)
        return (not grid or grid:isValidChunk(x,y)) and s.cell:getChunk(x,y)==nil
    end
    function car:hasChunksAllAround()
        local s=state(self)
        if not s then return false end
        local grid=api.terrainGrid(s.cell)
        local x,y=center(self)
        for cy=y-1,y+1 do
            for cx=x-1,x+1 do
                if not grid or grid:isValidChunk(cx,cy) then
                    local chunk=s.cell:getChunk(cx,cy)
                    if not chunk or not chunk.loaded then return false end
                end
            end
        end
        return true
    end
    function car:checkSurroundingChunks()
        if not state(self) or not self.physics then return end
        local missing=not self:hasChunksAllAround()
        if missing~=(self.disableSimulationDueToLackOfSurroundingChunks==true) then
            self.disableSimulationDueToLackOfSurroundingChunks=missing
            self:setPhysicsActive(self.desirePhysicsActive==true)
        end
    end
    function car:isInvalidChunkAround(w,e,n,s)
        if w==nil then
            local v=self:getLinearVelocity(Vector3f.new())
            local dx,dz=math.abs(v.x),math.abs(v.z)
            w,e=v.x<0 and dx>dz,v.x>0 and dx>dz
            n,s=v.z<0 and dz>dx,v.z>0 and dz>dx
        end
        local x,y=center(self)
        local width=IsoChunkMap.chunkGridWidth
        for step=1,(width>7 and 2 or width>4 and 1 or 0) do
            if e and self:isNullChunk(x+step,y) or w and self:isNullChunk(x-step,y)
                or n and self:isNullChunk(x,y-step) or s and self:isNullChunk(x,y+step) then return true end
        end
        return false
    end
    function car:isInvalidChunkAhead()
        local v=self:getForwardVector(Vector3f.new())
        return self:isInvalidChunkAround(v.x<-.5,v.x>.5,v.z<-.5,v.z>.5)
    end
    function car:isInvalidChunkBehind()
        local v=self:getForwardVector(Vector3f.new())
        return self:isInvalidChunkAround(v.x>.5,v.x<-.5,v.z>.5,v.z<-.5)
    end
    function car:getWheelForwardVector(index,out)
        local row=self.wheelInfo and self.wheelInfo[index+1]
        if not row then return end
        local v=self:getForwardVector(out)
        local c,s=float(math.cos(row.steering)),float(math.sin(row.steering))
        return out:set(float(c*v.x+s*v.z),0,float(c*v.z-s*v.x))
    end
    function car:updateVelocityMultiplier()
        local script=self:getScript()
        if not self.physics or not script then return end
        local limit,mul=100000,1
        local speed=self:getSpeed2D()
        if script:getWheelCount()>0 then
            local cap=float(34-(self.breakingSlowFactor or 0))
            if speed>0 and speed>cap then limit,mul=cap,float(cap/speed) end
        elseif not self:getVehicleTowedBy() then limit,mul=0,float(.1) end
        self.physics.speedLimit,self.physics.velocityMultiplier=limit,mul
    end
    function car:updateBulletStatsWheel(i,values,point,friction,chance,period,amplitude)
        local wheel=self:getScript():getWheel(i)
        local key=wheel.getId and wheel:getId() or wheel.id
        local world=self:getWorldPos(wheel:getOffset(),point)
        local tire,spring=self:getPartById('Tire'..key),self:getPartById('Suspension'..key)
        local at=i*6
        if tire and tire:getInventoryItem() then
            local volume,cap=tire:getContainerContentAmount(),tire:getContainerCapacity()
            if not volume or not cap or cap<=10 then return false end
            values[at+1],values[at+2]=1,math.min(float(volume/(cap-10)),1)
            values[at+3]=float(friction*tire:getWheelFriction())
            if spring and spring:getInventoryItem() then
                values[at+4],values[at+5]=spring:getSuspensionDamping(),spring:getSuspensionCompression()
            else values[at+4],values[at+5]=float(.1),float(.1) end
        else
            values[at+1],values[at+2],values[at+3]=0,30,0
            values[at+4],values[at+5]=float(2.88),float(3.83)
        end
        local bump=chance>0 and ZombRand(chance)==0
        values[at+6]=bump and float(math.sin(period*world.x)*math.sin(period*world.y)*amplitude) or 0
        return true
    end
    function car:updateBulletStats()
        local s=state(self)
        if not s or s.unloaded or not self.physics or self:isBurnt() then return end
        local script=self:getScript()
        if not script then return end
        local values,point={},Vector3f.new()
        local amplitude,chance,grip=0,100,1
        if self:getCurrentAbsoluteSpeedKmHour()>1 then
            if self:isDoingOffroad() then
                grip=float(.7)
                if self:isInForest() then chance,amplitude=15,ZombRandFloat(.04,.13)
                else chance,amplitude=25,ZombRandFloat(.02,.1) end
            elseif ZombRand(100)<10 then amplitude=ZombRandFloat(.01,.05) end
        end
        if RainManager.isRaining() then grip=float(grip-float(.3)) end
        for i=0,script:getWheelCount()-1 do
            if not self:updateBulletStatsWheel(i,values,point,grip,chance,2.4,amplitude) then return end
        end
        self.physics.wheelParams=values
    end
    function car:setTireInflation(index,inflation)
        local controller=state(self) and self.physics
        if not controller or not self.wheelInfo[index+1] or index%1~=0 then return end
        if not controller.wheelParams then self:updateBulletStats() end
        if controller.wheelParams and inflation>=0 and inflation<=1 then
            controller.wheelParams[6*index+2]=float(inflation)
        end
    end
    function car:getSpeed2D()
        local v=self.velocity
        return v and float(math.sqrt(float(float(v.x*v.x)+float(v.z*v.z)))) or 0
    end
    function car:isAtRest()
        local physics=self:getController()
        if not physics then return true end
        if self.impulsesFromHitObjects and not self.impulsesFromHitObjects:isEmpty() then return false end
        if self.impulseFromServer and self.impulseFromServer.enable then return false end
        if math.abs(physics.engineForce)>=0.01 or self:getSpeed2D()>=0.025 then return false end
        if self.velocity and math.abs(self.velocity.y)>=0.5 then return false end
        local square=self:getSquare()
        if not square or not square:hasFloor() then return false end
        local frame=self:getWorldTransform(BaseVehicle.allocTransform())
        local height=cabin.height(frame)
        BaseVehicle.releaseTransform(frame)
        return height-square:getZ()<=0.2
    end
    function car:isAttachingTrailer() return (self.beginAttachTrailerMS or 0)~=0 end
    function car:beginAttachingTrailer()
        if state(self) then self.beginAttachTrailerMS=cabin.beginAttach(getTimeInMillis,self.beginAttachTrailerMS or 0) end
    end
    function car:stopAttachingTrailer()
        if state(self) then self.beginAttachTrailerMS=cabin.endAttach(self.beginAttachTrailerMS or 0) end
    end
    function car:setAddThumpWorldSound(add)
        if not state(self) then return end
        assert(type(add)=='boolean','invalid vehicle sound flag')
        self.addThumpWorldSound=cabin.thumpSound(self.addThumpWorldSound==true,add)
    end
    function car:isWaitingToReattachTowingPartner()
        return ((self.towingId or -1)~=-1 or (self.towedById or -1)~=-1) and (self.constraintTowing or -1)==-1
    end
    function car:isPhysicsActive() return self.physics~=nil and self.physics.isEnable end
    function car:setPhysicsActive(active,setStatic)
        local v,visited=self,{}
        while v and state(v) and not visited[v] do
            visited[v]=true
            v.desirePhysicsActive=active==true
            active=active and not v.disableSimulationDueToLackOfSurroundingChunks
            if v.physics then v.physics.isEnable=active==true end
            if active then v.physicActiveCheck=elapsed+3000 end
            v=v:getVehicleTowing()
        end
    end
    function driver:getPlayerDrivenVehicleNearby()
        local v=self.vehicleObject
        local s=state(v)
        if not s then return end
        local cx,cy=math.floor(v:getXi()/8),math.floor(v:getYi()/8)
        local p,q=BaseVehicle.allocVector2f(),BaseVehicle.allocVector2f()
        local best,nearest=9,nil
        local iter=s.cell:getVehicles():iterator()
        while iter:hasNext() do
            local other=iter:next()
            if other~=v and state(other) and state(other).cell==s.cell and other:getDriver()
                and math.abs(math.floor(other:getXi()/8)-cx)<=1 and math.abs(math.floor(other:getYi()/8)-cy)<=1 then
                local d=v:getClosestPointOnPoly(other,p,q)
                if d<best then nearest,best=other,d end
            end
        end
        BaseVehicle.releaseVector2f(p)
        BaseVehicle.releaseVector2f(q)
        return nearest
    end
    function driver:isPlayerDrivenVehicleNearby() return self:getPlayerDrivenVehicleNearby()~=nil end
    function driver:shouldBeActive()
        local current,visited=self,{}
        while current and not visited[current] do
            visited[current]=true
            local v=current.vehicleObject
            if v:isWaitingToReattachTowingPartner() then return false end
            if (v.physicActiveCheck or -1)~=-1 or not v:isAtRest()
                or v:isAttachingTrailer() or current:isPlayerDrivenVehicleNearby() then return true end
            local towing=v:getVehicleTowedBy()
            if not towing then return v:isEngineRunning() and math.abs(current.engineForce)>0.01 end
            current=towing:getController()
            if current and towing:isAttachingTrailer() then return true end
        end
        return false
    end
    do
        local function frameRate() return float(getGameTime():getMultiplier()/float(.8)) end
        local function traits(v)
            local p=v:getDriver()
            return p and p:hasTrait(CharacterTrait.SPEED_DEMON),p and p:hasTrait(CharacterTrait.SUNDAY_DRIVER)
        end
        function driver:updateRegulator()
            local c,v=self.clientControls,self.vehicleObject
            if self.regulatorTimer>0 then self.regulatorTimer=float(self.regulatorTimer-getGameTime():getThirtyFPSMultiplier()) end
            if not c.shift then
                if self.reverse or self.breaking then v:setRegulator(false) end
                return
            end
            if self.regulatorTimer>0 then return end
            local speed=v:getRegulatorSpeed()
            local adjust=v:isRegulator() or speed==0
            if c.forward then
                if adjust and speed<v:getMaxSpeed()+20 then
                    v:setRegulatorSpeed(speed==0 and v:getCurrentSpeedForRegulator() or speed+5)
                end
                v:setRegulator(true)
                self.regulatorTimer=20
            elseif c.backward then
                self.regulatorTimer=20
                if adjust and speed>=5 then v:setRegulatorSpeed(speed-5) end
                v:setRegulator(v:getRegulatorSpeed()>0)
                if v:getRegulatorSpeed()<=0 then v:setRegulatorSpeed(0) end
            end
        end
        function driver:control_NoControl()
            local v=self.vehicleObject
            self.engineForce,self.brakingForce=0,10
            if not v:getEngine() then v:changeTransmission(TransmissionNumber.N) return end
            local rpm,f=v:getEngineSpeed(),frameRate()
            if not v:isEngineRunning() then
                if rpm>0 then v:setEngineSpeed(math.max(rpm-float(50*f),0)) end
            elseif rpm>v:getScript():getEngineIdleSpeed() then
                if not v:isRegulator() then v:addEngineSpeed(float(-20*f)) end
            else v:addEngineSpeed(float(20*f)) end
            if not v:isRegulator() then v:changeTransmission(TransmissionNumber.N) end
            if v:getEngineSpeed()>1000 then self.brakingForce=15 end
        end
        function driver:control_Braking()
            local v=self.vehicleObject
            local delta=v:getEngineSpeed()>v:getScript():getEngineIdleSpeed() and -ZombRand(10,30) or ZombRand(20)
            v:addEngineSpeed(float(delta*frameRate()))
            v:changeTransmission(TransmissionNumber.N)
            self.engineForce=0
            self.brakingForce=float(v:getBrakingForce()*(self.clientControls.brake and 13 or 1))
        end
        function driver:control_Reverse(speed)
            local v,f=self.vehicleObject,frameRate()
            local fast,slow=traits(v)
            speed=float(speed*1.5)
            v:changeTransmission(TransmissionNumber.R)
            local target=float(float(1000*speed)/30)
            v:addEngineSpeed(-math.min(.5*(v:getEngineSpeed()-target),100)*f)
            v:addEngineSpeed(-math.min((fast and .06 or .02)*(v:getEngineSpeed()-7000),float(30-speed))*f)
            local rpm=v:getEngineSpeed()
            local force=float(-v:getEnginePower()*(.75+rpm/24000))
            if rpm>6000 then force=float(force*((7000-rpm)/1000)) end
            if slow then
                force=float(force*float(.7))
                if speed< -5 then force=float(force*float((15+speed)/10)) end
            end
            if speed< -v:getScript().maxSpeedReverse then force=0 end
            self.engineForce,self.brakingForce=force,0
        end
        local rpmSteps={10,8,7,6,5}
        function driver:control_ForwardNew(speed)
            local v,f=self.vehicleObject,frameRate()
            local fast,slow=traits(v)
            local gears,limit=v:getScript().gearRatioCount,v:getMaxSpeed()
            local values=v:getVehicleEngineRPM().rpmData
            local current=v:getTransmissionNumber()
            if not gears or gears<=0 or gears>8 or limit<=0 then return self:control_NoControl() end
            local span=float(limit/gears)
            local target=math.min(gears,math.floor(float(math.max(0,math.min(speed,limit))/span))+1)
            -- Missing script data cannot supply a gear curve.
            if not values[target] or current>0 and not values[current] then return self:control_NoControl() end
            if current==0 then v:changeTransmission(TransmissionNumber.fromIndex(target))
            elseif current>=1 and current<target and v:getEngineSpeed()>=values[current].gearChange
                and speed>=float(current*span) then
                v:changeTransmission(TransmissionNumber.fromIndex(target))
                v:setEngineSpeed(values[target].afterGearChange)
            end
            current=v:getTransmissionNumber()
            if current>=1 and current<gears then
                v:setEngineSpeed(math.min(v:getEngineSpeed(),float(values[current].gearChange+100)))
            end
            local difference=v:getEngineSpeed()-values[target].gearChange
            if difference>0 then v:addEngineSpeed(-math.min(difference*.5,10)*f)
            else v:addEngineSpeed(float((rpmSteps[current] or 4)*f)) end
            local rpm=v:getEngineSpeed()
            local power=float(v:getEnginePower()*(current==1 and 1.5 or 1))
            local force=float(power*(float(.3)+rpm/30000))
            force=float(force-float(force*float(speed/200)))
            local tow=v:getVehicleTowing()
            if speed<15 and tow and tow:isBurnt() then
                force=float(2*float(force*math.min(float(1.2),float(tow:getMass()/500))))
            end
            if rpm>6000 then force=float(force*float((7000-float(rpm))/1000)) end
            if slow then
                force=float(force*.75)
                if speed>float(limit*float(.6)) then force=float(force*float((limit*.75+20-speed)/20)) end
            end
            local ceiling=fast and float(limit*float(1.15)) or limit
            if speed>ceiling then force=float(force*float((ceiling+20-speed)/20)) end
            if self.clientControls.wasUsingParkingBrakes then
                self.clientControls.wasUsingParkingBrakes=false
                force=float(force*8)
            end
            self.engineForce,self.brakingForce=force,0
        end
        function driver:updateBackSignal()
            local v=self.vehicleObject
            if self.reverse and v:isEngineRunning() and v:hasBackSignal() and not v:isBackSignalEmitting() then
                v:onBackMoveSignalStart()
            elseif not self.reverse and v:isBackSignalEmitting() then v:onBackMoveSignalStop() end
        end
        function car:stopSound(id) return self:getEmitter():stopSound(id) end
        function driver:updateRammingSound(speed)
            local v=self.vehicleObject
            local edge=v:getScript():getEngineIdleSpeed()*2
            local slip=v:isEngineRunning() and (speed<1 and self.engineForce>edge or speed>-.5 and self.engineForce< -edge)
            if slip and (v.ramSound or 0)==0 then
                v.ramSound=v:playSoundImpl('VehicleSkid',nil)
                v.ramSoundTime=getTimestampMs()+1000+ZombRand(2000)
            end
            if (v.ramSound or 0)~=0 and (not slip or v.ramSoundTime<getTimestampMs()) then
                v:stopSound(v.ramSound)
                v.ramSound=0
            end
        end
        local tireLoss={{'TireFrontLeft',1.2},{'TireFrontRight',1.2},{'TireRearLeft',1.3},{'TireRearRight',1.3}}
        function driver:checkTire(values)
            for _,rule in ipairs(tireLoss) do
                local tire=self.vehicleObject:getPartById(rule[1])
                if not tire or not tire:getInventoryItem() then
                    values.brakingForce=float(values.brakingForce/rule[2])
                    values.engineForce=float(values.engineForce/rule[2])
                end
            end
        end
        function driver:park()
            local current,seen=self,{}
            while current and not seen[current] do
                seen[current]=true
                current.gas,current.reverse,current.wasGas,current.wasGasR=false,false,false,false
                current.clientControls:reset()
                current.vehicleObject:changeTransmission(TransmissionNumber.N)
                local trailer=current.vehicleObject:getVehicleTowing()
                current=trailer and trailer:getController()
            end
        end
        function driver:updateTrailer()
            local v=self.vehicleObject
            local tow=v:getVehicleTowedBy()
            if tow and not tow:getDriver() and v:getDriver() then
                v:addPointConstraint(nil,tow,v:getTowAttachmentSelf(),tow:getTowAttachmentSelf())
            end
        end
        function driver:delayCommandWhileDrunk(input)
            local level=self.vehicleObject:getDriver():getMoodles():getMoodleLevel(MoodleType.DRUNK)
            self.delayTimer=float((self.delayTimer or 0)+getGameTime():getMultiplier())
            if Rand.AdjustForFramerate(4*level)<self.delayTimer then self.delayTimer=0 return input end
            if type(input)=='boolean' then return false end
            return 0
        end
        local function applySteering(self,v,c)
            local steer,rate=self.vehicleSteering,frameRate()
            if math.abs(c.steering)>.1 and v:getMaxSpeed()>0 then
                local scale=math.max(float(.1),float(1-float(self.speed/v:getMaxSpeed())))
                steer=float(steer-float(float(float(c.steering+steer)*float(.06))*rate*scale))
            elseif math.abs(steer)<=.04 then steer=0
            elseif steer>0 then steer=math.max(0,float(steer-float(float(.04)*rate)))
            else steer=math.min(0,float(steer+float(float(.04)*rate))) end
            local bound=v:getMaxSpeed()>0 and v:getScript():getSteeringClamp(self.speed) or 0
            self.vehicleSteering=math.max(-bound,math.min(bound,steer))
            local data=CarController.BulletVariables.new():set(v,self.engineForce,self.brakingForce,self.vehicleSteering)
            self:checkTire(data)
            self.engineForce,self.brakingForce=data.engineForce,data.brakingForce
            if v:isDoingOffroad() then
                local transmission=math.max(1,math.min(8,v:getTransmissionNumber()))
                local efficiency=v:getScript():getOffroadEfficiency()
                local ratio=float(float(1-float((transmission-1)/15))*float(v:getVehicleTowing() and .8 or .6))
                self.engineForce=float(self.engineForce*float(ratio*efficiency))
            end
            v:setCurrentSteering(self.vehicleSteering)
            v:setBraking(self.breaking)
        end
        function driver:update()
            local v,c=self.vehicleObject,self.clientControls
            if v:getController()~=self or not state(v) or state(v).unloaded or v:getVehicleTowedBy() then return end
            local actor=v:getDriver()
            self.speed=v:getCurrentSpeedKmHour()
            local delta,alignment=v:getSpeed2D(),0
            if delta>.5 then
                local f=v:getForwardVector(Vector3f.new())
                alignment=float(float(v.velocity.x/delta)*f.x+float(v.velocity.z/delta)*f.z)
            end
            self.gas,self.reverse,self.breaking=false,false,false
            if c.brake or c.forward and c.backward then self.breaking=true
            elseif c.forward then self.gas,self.breaking=alignment>=0,alignment<0
            elseif c.backward then self.reverse,self.breaking=alignment<=0,alignment>0 end
            if actor and actor.getMoodles and actor:getMoodles():getMoodleLevel(MoodleType.DRUNK)>1
                and v:getEngineState()~=states().Idle then
                if self.breaking and not self.wasBreaking then self.breaking=self:delayCommandWhileDrunk(true) end
                if self.gas and not self.wasGas then self.gas=self:delayCommandWhileDrunk(true) end
                if self.reverse and not self.wasGasR then self.reverse=self:delayCommandWhileDrunk(true) end
                if c.steering~=0 and not self.wasSteering then c.steering=self:delayCommandWhileDrunk(c.steering) end
            end
            self:updateRegulator()
            self.wasBreaking,self.wasGas,self.wasGasR,self.wasSteering=self.breaking,self.gas,self.reverse,c.steering~=0
            if not self.reverse and v:isInvalidChunkAhead() or not self.gas and v:isInvalidChunkBehind() then
                self.breaking,self.gas,self.reverse=true,false,false
            end
            if c.shift then self.gas,self.reverse,self.breaking,c.wasUsingParkingBrakes=false,false,false,false end
            local deltaThrottle=float(getGameTime():getMultiplier()/30)
            v.throttle=math.max(0,math.min(1,float(v:getThrottle()+((self.gas or self.reverse) and deltaThrottle or -deltaThrottle))))
            if v:isRegulator() and not self.gas and not self.reverse then
                v.throttle=.5
                if self.speed<v:getRegulatorSpeed() then self.gas=true end
            end
            if self.breaking then self:control_Braking()
            elseif self.gas then self:control_ForwardNew(self.speed)
            elseif self.reverse then self:control_Reverse(self.speed)
            else self:control_NoControl() end
            self:updateBackSignal()
            self:updateRammingSound(self.speed)
            applySteering(self,v,c)
            if not v:isEngineRunning() then self.acceleratorOn=false self:park() end
        end
        function car:updatePhysics()
            if state(self) and self.physics then self.physics:update() end
        end
    end
    function driver:checkShouldBeActive()
        local v=self.vehicleObject
        if self:shouldBeActive() then
            if not self.isEnable then v:setPhysicsActive(true) end
            self.atRestTimer=1
        elseif self.isEnable and v:isAtRest() then
            if self.atRestTimer>0 then self.atRestTimer=float(self.atRestTimer-getGameTime():getTimeDelta()) end
            if self.atRestTimer<=0 then v:setPhysicsActive(false) end
        end
    end
    function car:isGoodCar() return self.goodCar==true end
    function car:setGoodCar(value) if state(self) then self.goodCar=value==true end end
    function car:getMechanicalID() return self.mechanicalId or 0 end
    function car:createPhysics(spawnSwap)
        local s=state(self)
        if not s or s.initializing or s.unloaded or s.retired or not api.scratchCell(s.cell) then return end
        if self.id==-1 then
            local manager=garage[s.cell]
            if not manager then manager=VehicleManager.new() garage[s.cell]=manager end
            local id=manager.idToVehicle:allocateID()
            if id<0 then return end
            self.id=id
            manager:registerVehicle(self)
        end
        if #self.parts==0 then self:setScript(self.script) end
        s.initializing=true
        if not spawnSwap then api.fire('OnSpawnVehicleStart',self) end
        s.initializing=false
        local script=self:getScript()
        if self.physics or not script then return end
        if self.skin==-1 then self:setSkinIndex(ZombRand(self:getSkinCount())) end
        self.physics=CarController.new(self)
        self.interpolation=VehicleInterpolation.new()
        self.networkUpdateTime=0
        self.wheelInfo={}
        for i=1,math.max(4,script:getWheelCount()) do
            self.wheelInfo[i]={steering=0,rotation=0,skidInfo=0,suspensionLength=0}
        end
        self.savedPhysicsZ=nil
        if not self.created then
            self.created=true
            local opt=getSandboxOptions():getOptionByName('RecentlySurvivorVehicles')
            local chance=({0,10,30,50})[opt and opt:getValue() or 3] or 30
            if ZombRand(100)<chance then self:setGoodCar(true) end
        end
        self.lights={}
        for _,p in ipairs(self.parts) do
            if p:getLight() then self.lights[#self.lights+1]=p end
        end
        self:setInitialMass(script:getMass())
        self:setMaxSpeed(script.maxSpeed)
        s.cell:getVehicles():add(self)
        self:updateTotalMass()
        self:updateDamageOverlayLater()
        self:updatePartStats()
        self:updateBulletStats()
        self.mechanicalId=ZombRand(100000)
        live[self]=true
        api.fire('OnSpawnVehicleEnd',self)
    end
    -- Cooperative queues for the private cells. The script keeps one copy
    -- of each parts tree. Only scalar motion state is copied at save time.
    do
        local stores,loading,writes,ready={},{},{},{}
        local seen,used,forceSave,draining={},0,false,false
        local vehicleStore={}
        VehiclesDB2={INVALID_ID=-1,instance=setmetatable({},{__index=vehicleStore,__metatable=false})}
        local instance=VehiclesDB2.instance
        local function store(cell)
            if not api.scratchCell(cell) then return end
            local d=stores[cell]
            if not d then
                d={cell=cell,byId={},buckets={},seen={},members=setmetatable({},{__mode='k'})}
                stores[cell]=d
            end
            return d
        end
        local function seenKey(x,y)
            if type(x)~='number' or type(y)~='number' or x%1~=0 or y%1~=0 then return end
            -- Same low 32 bits as (wy << 16) | wx, including signed coordinates.
            local upper,mask=math.floor(x/65536)%65536,y%65536
            local key,weight=x%65536,65536
            for i=1,16 do
                if upper%2==1 or mask%2==1 then key=key+weight end
                upper,mask,weight=math.floor(upper/2),math.floor(mask/2),weight*2
            end
            return key
        end
        function vehicleStore:setChunkSeen(x,y,cell)
            local key=seenKey(x,y)
            if not key then return end
            if not cell then seen[key]=true
            elseif api.scratchCell(cell) then store(cell).seen[key]=true end
        end
        function vehicleStore:isChunkSeen(x,y,cell)
            local key=seenKey(x,y)
            if cell then return stores[cell]~=nil and stores[cell].seen[key]==true end
            if seen[key] then return true end
            for _,d in pairs(stores) do if d.seen[key] then return true end end
            return false
        end
        local function allocateVehicleSQLID()
            if used>=2147483646 then error('ran out of unused vehicle ids') end
            used=used+1
            return used
        end
        local function binding(v,create)
            local p=state(v)
            if not p or unloaded[v] or p.retired or not api.scratchCell(p.cell) then return end
            if not p.db and create then
                local d=store(p.cell)
                p.db={id=allocateVehicleSQLID(),store=d}
                d.members[v]=p.db
            end
            if p.db then v.sqlId=p.db.id end
            return p.db
        end
        function vehicleStore:setVehicleLoaded(v)
            local b=binding(v,true)
            if b and not state(v).unloaded then b.loaded=true end
        end
        function vehicleStore:setVehicleUnloaded(v)
            local b=binding(v,false)
            if b then b.loaded=nil end
        end
        function vehicleStore:isVehicleLoaded(v)
            local b=binding(v,false)
            return b~=nil and b.loaded==true
        end
        local function finite(n) return type(n)=='number' and math.abs(n)<2147483644 end
        local function copyPose(q)
            if q and finite(q[1]) and finite(q[2]) and finite(q[3]) and finite(q[4]) then
                return {q[1],q[2],q[3],q[4]}
            end
        end
        local function captureVehicle(v,cell)
            local p=state(v)
            if not p or p.unloaded or unloaded[v] or p.retired or cell and p.cell~=cell then return end
            local x,y,z=v.x,v.y,v.z
            if not finite(x) or not finite(y) or not finite(z) then return end
            local b=binding(v,true)
            if not b then return end
            return {b=b,v=v,x=x,y=y,z=z,wx=math.floor(x/8),wy=math.floor(y/8),
                pose=copyPose(v.pose),speed=v.speed,inMeta=v:shouldUpdateInMeta(),worldVersion=251}
        end
        -- A token is invalidated at submission, before any queued read can
        -- attach an older image. A synchronous unload supersedes queued saves.
        local function current(image)
            local b=image.b
            return b.latest==image and stores[b.store.cell]==b.store and state(image.v).db==b
        end
        local function bucketKey(wx,wy) return wx..','..wy end
        local function forgetVehicle(d,id)
            local old=d.byId[id]
            if not old then return end
            local key=bucketKey(old.wx,old.wy)
            local bucket=d.buckets[key]
            for i,row in ipairs(bucket) do
                if old==row then table.remove(bucket,i) break end
            end
            if #bucket==0 then d.buckets[key]=nil end
            d.byId[id]=nil
        end
        local function writeVehicle(image)
            if not current(image) then return end
            local d,id=image.b.store,image.b.id
            forgetVehicle(d,id)
            if image.erase then image.b.latest=nil return end
            local key=bucketKey(image.wx,image.wy)
            local bucket=d.buckets[key] or {}
            d.buckets[key],d.byId[id]=bucket,image
            bucket[#bucket+1]=image
        end
        local function submit(image)
            if image then
                image.b.latest=image
                writes[#writes+1]=image
            end
        end
        function vehicleStore:addVehicle(v) submit(captureVehicle(v)) end
        function vehicleStore:updateVehicle(v) submit(captureVehicle(v)) end
        function vehicleStore:removeVehicle(v)
            local b=binding(v,false)
            if b then submit({b=b,v=v,erase=true}) end
        end
        function vehicleStore:updateVehicleAndTrailer(v)
            if not state(v) or unloaded[v] then return end
            instance:updateVehicle(v)
            local peer=v:getVehicleTowing()
            if peer and state(peer) and state(peer).cell==state(v).cell then instance:updateVehicle(peer) end
        end
        function vehicleStore:setForceSave() forceSave=true end
        function vehicleStore:unloadChunk(ch)
            local cell=api.terrainCell(ch)
            if not cell then return end
            local staged={}
            for i=0,ch.vehicles:size()-1 do
                local image=captureVehicle(ch.vehicles:get(i),cell)
                if image then staged[#staged+1]=image end
            end
            for _,image in ipairs(staged) do
                image.b.latest=image
                writeVehicle(image)
            end
        end
        local function attachVehicle(v,ch,crashed)
            local p=state(v)
            if not p or p.retired or p.initializing or unloaded[v] or not api.scratchCell(p.cell) then return end
            if ch and api.terrainCell(ch)~=p.cell then return end
            if p.unloaded then VirtualVehicleManager.getInstance():removeFromMeta(v) end
            if p.unloaded then return end
            local b=binding(v,true)
            if b.chunk and b.chunk~=ch then return end
            if ch then
                b.chunk,v.chunk=ch,ch
                if not ch.vehicles:contains(v) then ch.vehicles:add(v) end
            end
            if b.present then return end
            b.present=true
            instance:setVehicleLoaded(v)
            v.addedToWorld,v.removedFromWorld,v.abandonReattachSeconds=true,false,0
            if not v.physics then v:createPhysics() end
            if not b.present or p.db~=b or not api.scratchCell(p.cell) then return end
            p.cell:getVehicles():add(v)
            v:getParts():addToWorld()
            if v:getEngine() then v:getVehicleEngine():addToWorld() end
            if v:isSirening() and (v:getSirenStartTime() or 0)<=0 then v:setSirenStartTime(getGameTime():getWorldAgeHours()) end
            if ch and ch.jobType~=api.enumClass('zombie.iso.IsoChunk$JobType').SoftReset then
                PolygonalMap2.instance:addVehicleToWorld(v)
                if not p.issuedKey and not v:isPreviouslyEntered() and not v:isPreviouslyMoved()
                    and not v:isHotwired() and not v:isBurnt() then v:trySpawnKey(crashed) end
            end
        end
        function car:addToWorld(crashed)
            local p=state(self)
            if not p or p.retired or unloaded[self] or not api.scratchCell(p.cell) then return end
            local ch=p.cell:getChunk(math.floor(self.x/8),math.floor(self.y/8))
            attachVehicle(self,ch,crashed)
        end
        function car:removeVehicleSounds()
            if state(self) and self.vehicleSounds and not self:shouldUpdateInMeta() then self.vehicleSounds:remove() end
        end
        local function leaveVehicle(v,dispose)
            local p=state(v)
            if not p or unloaded[v] or p.initializing or not api.scratchCell(p.cell) then return end
            if not dispose and v:hasPassenger() then return end
            if p.db then
                instance:setVehicleUnloaded(v)
                local ch=p.db.chunk
                if ch then ch.vehicles:remove(v) end
                p.db.chunk,p.db.present=nil,nil
            end
            if not p.unloaded then v:getParts():removeFromWorld() end
            v.chunk,v.addedToWorld,v.removedFromWorld=nil,false,true
            if IsoChunk.removeFromCheckedVehicles then IsoChunk.removeFromCheckedVehicles(v) end
            live[v]=nil
            local m=garage[p.cell]
            if m and m:getVehicleByID(v:getId())==v then m:removeFromWorld(v) end
            v.physics=nil
            p.cell:getVehicles():remove(v)
            PolygonalMap2.instance:removeVehicleFromWorld(v)
            if not p.unloaded then v:removeVehicleSounds() end
            if v.emitter then v.emitter:stopAll() v.emitter=nil end
            return true
        end
        function car:removeFromWorld() leaveVehicle(self,false) end
        function car:permanentlyRemove()
            local p=state(self)
            if not p or p.retired or p.unloaded or unloaded[self] or p.initializing
                or not api.scratchCell(p.cell) or not p.animals:isEmpty() then return end
            for i=0,self:getMaxPassengers()-1 do
                local actor=self:getCharacter(i)
                if actor and not self:exit(actor) then return end
            end
            if leaveVehicle(self,false) then
                instance:removeVehicle(self)
                if self.vehicleSounds then self.vehicleSounds:remove() end
                p.retired=true
            end
        end
        local function readVehicles(job)
            local d=job.store
            if stores[d.cell]~=d then return end
            local function append(image)
                if current(image) and not image.b.loaded then job.rows[#job.rows+1]=image end
            end
            if job.meta then
                for _,image in pairs(d.byId) do if image.inMeta then append(image) end end
            else
                for _,image in ipairs(d.buckets[bucketKey(job.wx,job.wy)] or {}) do append(image) end
            end
        end
        local function restoreVehicle(image,ch,activate)
            local b,v=image.b,image.v
            if not current(image) or b.loaded or b.present or b.chunk and b.chunk~=ch then return end
            local p=state(v)
            if p.retired or p.initializing or v:hasPassenger() or v:getVehicleTowing() or v:getVehicleTowedBy() then return end
            if not ch then
                if not p.unloaded and v:shouldUpdateInMeta() then VirtualVehicleManager.getInstance():addToMeta(v) end
                return
            end
            if not ch:getGridSquare(math.floor(image.x)%8,math.floor(image.y)%8,0) then return end
            v.x,v.y,v.z,v.pose,v.speed=image.x,image.y,image.z,copyPose(image.pose),image.speed
            p.transform,v.polyDirty=nil,true
            b.chunk,v.chunk=ch,ch
            if not ch.vehicles:contains(v) then ch.vehicles:add(v) end
            if activate then attachVehicle(v,ch) end
        end
        do
            -- Pairing is local to this scratch cell. The server records a tow
            -- relationship and driver authority, without a client physics joint.
            local function owner(v)
                local p=state(v)
                if p and not unloaded[v] and not p.retired and not p.unloaded
                    and not v.removedFromWorld and api.scratchCell(p.cell) then return p.cell end
            end
            local function validPlayer(p,cell)
                return not p or api.isPreviewPlayer(p) and p:getCell()==cell
            end
            local function mode() return api.enumClass('zombie.vehicles.BaseVehicle$Authorization') end
            local function transfer(v,p)
                v:setNetPlayerAuthorization(mode().LocalCollide,p:getOnlineID())
                v.authSimulationTime=getTimestampMs()
            end
            function car:authorizationChanged(actor)
                local cell=owner(self)
                if not cell then return end
                if not actor then self:setNetPlayerAuthorization(mode().Server,-1)
                elseif api.isPreviewActor(actor) and actor:getCell()==cell and actor.getOnlineID then
                    self:setNetPlayerAuthorization(mode().Local,actor:getOnlineID())
                end
            end
            function car:constraintChanged()
                local cell=owner(self)
                if not cell then return end
                local controller=self:getController()
                self:setPhysicsActive(controller~=nil and controller:shouldBeActive())
                self.constraintChangedTime=getTimestampMs()
                local other=self:getTowingPartner()
                if other and owner(other)~=cell then return end
                local driver=(self:getVehicleTowedBy() or self):getDriver()
                self:authorizationChanged(driver)
                if other then other:authorizationChanged(driver) end
            end
            function car:breakConstraint(player,forget,remote)
                if type(player)=='boolean' then player,forget,remote=nil,player,forget end
                local cell,other=owner(self),self:getTowingPartner()
                if not cell or not validPlayer(player,cell) or other and owner(other)~=cell then return end
                self.constraintTowing=-1
                if other then
                    local first,second=self,other
                    if self:getVehicleTowedBy() then first,second=other,self end
                    local a,b=first.towingId,second.towedById
                    local left,right=first.towSelf,first.towOther
                    local m=garage[cell]
                    if m and not remote then m:detachTowing(first,second) end
                    first.towing,second.towedBy,other.constraintTowing=nil,nil,-1
                    first.towSelf,first.towOther,second.towSelf,second.towOther=left,right,right,left
                    first.towingId,second.towedById=forget and -1 or a,forget and -1 or b
                    other:constraintChanged()
                end
                self:constraintChanged()
                if player then
                    if other and other:isNetPlayerAuthorization(mode().Server) then transfer(other,player) end
                    if self:isNetPlayerAuthorization(mode().Server) then transfer(self,player) end
                end
            end
            function car:addPointConstraint(player,peer,a,b,remote)
                local cell=owner(self)
                if not cell or peer==self or owner(peer)~=cell or not validPlayer(player,cell) then return end
                if not self:getTowingLocalPos(a) or not peer:getTowedByLocalPos(b) then return end
                self:setPreviouslyMoved(true)
                self:breakConstraint(true,remote)
                peer:breakConstraint(true,remote)
                local m=garage[cell]
                local known=m and m:getVehicleByID(self:getId())==self and m:getVehicleByID(peer:getId())==peer
                if known and not remote then
                    m:attachTowing(self,peer,a,b)
                    if self:getVehicleTowing()~=peer then return end
                else
                    self:setVehicleTowing(peer,a,b)
                    peer:setVehicleTowedBy(self,a,b)
                end
                peer.constraintTowing=self.constraintTowing
                self:constraintChanged()
                peer:constraintChanged()
                if player and self:isNetPlayerAuthorization(mode().Server) and peer:isNetPlayerAuthorization(mode().Server) then
                    transfer(self,player)
                    transfer(peer,player)
                end
            end
            function car:positionTrailer(trailer)
                local cell=owner(self)
                if not cell or self==trailer or owner(trailer)~=cell then return end
                local tow=self:getTowingWorldPos('trailer')
                local socket=trailer:getTowedByWorldPos('trailer')
                if not tow or not socket then return end
                local x=float(tow.x-float(socket.x-trailer:getX()))
                local y=float(tow.y-float(socket.y-trailer:getY()))
                local dest=cell:getGridSquare(math.floor(x),math.floor(y),0)
                if not api.scratchSquare(dest) then return end
                local db=state(trailer).db
                local chunk=dest:getChunk()
                if db and db.present and db.chunk~=chunk then
                    if not db.chunk or not db.chunk.vehicles:contains(trailer) or chunk.vehicles:contains(trailer)
                        or api.terrainCell(chunk)~=cell then return end
                    db.chunk.vehicles:remove(trailer)
                    chunk.vehicles:add(trailer)
                    trailer.chunk,db.chunk=chunk,chunk
                end
                local frame=trailer:getWorldTransform(BaseVehicle.allocTransform())
                frame.origin:set(x,frame.origin.y,y)
                trailer:setWorldTransform(frame)
                BaseVehicle.releaseTransform(frame)
                trailer:setX(x)
                trailer:setY(y)
                trailer.lastX,trailer.lastY=x,y
                self:addPointConstraint(nil,trailer,'trailer','trailer')
                if db and db.present then instance:updateVehicleAndTrailer(self) end
            end
        end
        function api.cancelVehicleRead(ch)
            loading[ch],ch.loadVehiclesObject=nil,nil
        end
        local function deliverVehicles(job,activate)
            local ch,d=job.chunk,job.store
            if stores[d.cell]~=d or not api.scratchCell(d.cell) then return end
            local function valid()
                return loading[ch]==job and ch.loadVehiclesObject==job.token and ch.wx==job.wx and ch.wy==job.wy
                    and api.terrainCell(ch)==d.cell and (not activate or d.cell:getChunk(job.wx,job.wy)==ch)
            end
            for _,image in ipairs(job.rows) do
                if ch and not valid() then break end
                restoreVehicle(image,ch,activate)
            end
            if ch and loading[ch]==job then api.cancelVehicleRead(ch) end
        end
        local function queueRead(ch)
            local d=store(api.terrainCell(ch))
            if not d then return end
            local job={store=d,chunk=ch,wx=ch.wx,wy=ch.wy,token={},rows={}}
            loading[ch],ch.loadVehiclesObject=job,job.token
            return job
        end
        function vehicleStore:loadChunkMain(ch)
            local job=queueRead(ch)
            if job then writes[#writes+1]=job end
        end
        function vehicleStore:loadChunk(ch)
            local job=queueRead(ch)
            if job then readVehicles(job) deliverVehicles(job,false) end
        end
        function vehicleStore:loadVehiclesInMeta()
            for _,d in pairs(stores) do writes[#writes+1]={store=d,meta=true,rows={}} end
        end
        function vehicleStore:updateWorldStreamer()
            local jobs=writes
            writes={}
            for _,job in ipairs(jobs) do
                if job.b then writeVehicle(job)
                elseif job.meta or loading[job.chunk]==job then
                    readVehicles(job)
                    ready[#ready+1]=job
                end
            end
        end
        local function deliverQueue()
            local jobs=ready
            ready={}
            if forceSave and not isServer() and not isClient() then
                forceSave=false
                for i=0,3 do
                    local actor=getSpecificPlayer(i)
                    local v=actor and actor:getVehicle()
                    if state(v) and v:isEngineRunning() then instance:updateVehicleAndTrailer(v) end
                end
            end
            for _,job in ipairs(jobs) do deliverVehicles(job,true) end
        end
        function vehicleStore:updateMain()
            if draining then return end
            draining=true
            local ok,message=api.protectedCall(deliverQueue)
            draining=false
            if not ok then error(message) end
        end
        function api.activateVehicleChunk(ch,cell)
            if not api.scratchCell(cell) or api.terrainCell(ch)~=cell then return end
            local d=store(cell)
            instance:setChunkSeen(ch.wx,ch.wy,cell)
            if not loading[ch] and d.buckets[bucketKey(ch.wx,ch.wy)] then instance:loadChunk(ch) end
            local staged={}
            for i=0,ch.vehicles:size()-1 do staged[#staged+1]=ch.vehicles:get(i) end
            for _,v in ipairs(staged) do
                local p=state(v)
                if p and p.cell==cell and not unloaded[v] and not p.retired then
                    local new=not p.db
                    attachVehicle(v,ch)
                    if new and p.db and p.db.present then instance:addVehicle(v) end
                end
            end
        end
        function api.canReleaseVehicles(ch,cell)
            local found={}
            for i=0,ch.vehicles:size()-1 do
                local v=ch.vehicles:get(i)
                local p=state(v)
                if not p or p.cell~=cell or p.initializing or p.retired or p.unloaded or unloaded[v]
                    or found[v] or not p.db or p.db.chunk~=ch or not p.db.present
                    or v:hasPassenger() or not p.animals:isEmpty() or v:getVehicleTowing() or v:getVehicleTowedBy()
                    or not finite(v.x) or not finite(v.y) or not finite(v.z)
                    or math.floor(v.x/8)~=ch.wx or math.floor(v.y/8)~=ch.wy then return false end
                found[v]=true
            end
            return true
        end
        function api.deactivateVehicleChunk(ch,cell,dispose)
            api.cancelVehicleRead(ch)
            if ch.vehicles:isEmpty() then return end
            if not dispose then
                assert(api.canReleaseVehicles(ch,cell),'vehicle changed during chunk save')
                instance:unloadChunk(ch)
            end
            for i=ch.vehicles:size()-1,0,-1 do
                local v=ch.vehicles:get(i)
                local p=state(v)
                if p and p.cell==cell and not unloaded[v] and leaveVehicle(v,dispose) and not dispose
                    and v:shouldUpdateInMeta() then VirtualVehicleManager.getInstance():addToMeta(v) end
            end
        end
        local function clearStore(d,dispose)
            for ch,job in pairs(loading) do if job.store==d then api.cancelVehicleRead(ch) end end
            for v,b in pairs(d.members) do
                local p=state(v)
                if p and p.db==b then
                    if p.unloaded then VirtualVehicleManager.getInstance():removeFromMeta(v) end
                    if dispose and b.present then leaveVehicle(v,true) end
                    p.db,v.sqlId=nil,-1
                end
            end
            stores[d.cell]=nil
        end
        function api.disposeVehicleCell(cell)
            if stores[cell] then clearStore(stores[cell],true) end
            if garage[cell] then garage[cell]:Reset() garage[cell]=nil end
        end
        function vehicleStore:Reset()
            if draining then return end
            instance:updateWorldStreamer()
            for _,d in pairs(stores) do clearStore(d,false) end
            writes,ready,seen,used,forceSave={},{},{},0,false
        end
        function vehicleStore:init()
            -- Rebuild allocation state without assigning IDs from writable script fields.
            for _,d in pairs(stores) do
                for _,b in pairs(d.members) do used=math.max(used,b.id) end
                for _,row in pairs(d.byId) do instance:setChunkSeen(row.wx,row.wy,d.cell) end
            end
        end
        instance:init()
        local beforeVehicleQueues=api.replaceTime
        function api.replaceTime(values)
            beforeVehicleQueues(values)
            if #writes>0 then instance:updateWorldStreamer() end
            if #ready>0 or forceSave and not isServer() then instance:updateMain() end
        end
    end
    local previous=api.replaceTime
    function api.replaceTime(values)
        previous(values)
        if not next(live) or GameTime.isGamePaused() then return end
        elapsed=elapsed+getGameTime():getTimeDelta()*1000
        for v in pairs(live) do
            if not state(v) or state(v).unloaded or v.removedFromWorld or not v.physics then live[v]=nil
            else
                if (v.physicActiveCheck or -1)<=elapsed then v.physicActiveCheck=-1 end
                v:checkSurroundingChunks()
                v.physics:checkShouldBeActive()
                v:applyAccumulatedImpulsesFromHitObjectsToPhysics()
                if v:getVehicleTowedBy() and v:getScript():getWheelCount()>0 then
                    v.physics:updateTrailer()
                elseif v:getDriver() and not v.disableSimulationDueToLackOfSurroundingChunks then
                    v:updatePhysics()
                end
                if v:needPartsUpdate() or v:isMechanicUIOpen() or v.vehicleAlarm and v.vehicleAlarm:isActive() then
                    v:updateParts()
                else v:drainBatteryUpdateHack() end
                if v:isEngineRunning() or v:getVehicleTowedBy() then v:updateBulletStats() end
                v:updateVelocityMultiplier()
                if v.interpolation and #v.interpolation.buffer>0 then
                    local manager=garage[state(v).cell]
                    local tow=v:getVehicleTowedBy()
                    if manager then manager:updateVehiclePos(v,tow and tow.interpolation) end
                end
            end
        end
    end
end
function car:setVehicleTowing(peer,a,b)
    if not state(self) or self==peer or peer and not state(peer) then return end
    self.towing,self.towingId=peer,peer and peer:getSqlId() or -1
    self.towSelf,self.towOther,self.rowConstraintZOffset=a,b,0
end
function car:setVehicleTowedBy(peer,a,b)
    if not state(self) or self==peer or peer and not state(peer) then return end
    self.towedBy,self.towedById=peer,peer and peer:getSqlId() or -1
    self.towSelf,self.towOther,self.rowConstraintZOffset=b,a,0
end
function api.installVehicleGears()
    local gears=api.enumClass('zombie.vehicles.TransmissionNumber')
    local entries=gears.values()
    function gears.fromIndex(i) return entries[i+2] or gears.N end
    local function index(self) return self:ordinal()-1 end
    local function shift(self,count,step)
        local n=index(self)
        if n==-1 or n==count then return self end
        return gears.fromIndex(n+step)
    end
    local function up(self,count) return shift(self,count,1) end
    local function down(self,count) return shift(self,count,-1) end
    local function label(self) return index(self)<=0 and self:name() or tostring(index(self)) end
    for _,v in ipairs(entries) do v.getIndex,v.getNext,v.getPrev,v.getString=index,up,down,label end
    TransmissionNumber=gears
    function car:getTransmissionNumber() return index(self.gear or gears.N) end
    function car:getTransmissionNumberLetter() return cabin.gearLabel(self,gears.N) end
    function car:changeTransmission(gear)
        if state(self) and gear and entries[gear:ordinal()+1]==gear then self.gear=gear end
    end
end
-- Private car previews use the same field names as the parked projections.
-- Only these private instances accept control and equipment replacements.
do
    local casts={float=float,int=function(n) return (math.modf(n)) end,
        boolean=function(value) assert(type(value)=='boolean') return value end,
        String=function(value) assert(value==nil or type(value)=='string') return value end}
    local function bind(name,key,ty,mode)
        if mode=='read' then
            car[name]=function(self)
                local value=self[key]
                if value==nil then
                    if ty=='boolean' then return false end
                    if ty=='float' then return 0 end
                end
                return value
            end
        elseif mode=='write' then
            local cast=assert(casts[ty])
            car[name]=function(self,value) if state(self) then self[key]=cast(value) end end
        else
            local bit=tonumber(key)
            car[name]=function(self,p)
                if not state(self) then return end
                if mode~='car' then
                    if not self.parts:contains(p) then return end
                    if mode=='delta' then
                        local v=p:getInventoryItem()
                        if not v or not v:IsDrainable() then return end
                    end
                    if mode~='light' then p:setFlag(bit) end
                end
                changed(self,bit)
            end
        end
    end
    -- Generated by tools/vehicle_controls.py
    local declarations=[[
setPreviouslyMoved moved boolean write
setRegulator regulating boolean write
setRegulatorSpeed regulator float write
setZone zone String write
setVehicleType vehicleType String write
setKeyIsOnDoor keyOnDoor boolean write
setHotwired hotwired boolean write
setHotwiredBroken hotwiredBroken boolean write
setMechanicalID mechanicalId int write
setNeedPartsUpdate partsPending boolean write
setSpeedKmHour speed float write
setGoodCar goodCar boolean write
setBrakingForce brakingForce float write
setBaseQuality baseQuality float write
setCurrentSteering currentSteering float write
getZone zone String read
getVehicleType vehicleType String read
getBrakingForce brakingForce float read
getBaseQuality baseQuality float read
getCurrentSteering currentSteering float read
getBrakeSpeedBetweenUpdate brakeBetweenUpdatesSpeed float read
isGoodCar goodCar boolean read
isRegulator regulating boolean read
transmitEngine 4 mask car
transmitAlarmed 4096 mask car
transmitColorHSV 4096 mask car
transmitRust 4096 mask car
transmitSkinIndex 4096 mask car
transmitPartCondition 2048 mask part
transmitPartItem 128 mask part
transmitPartModData 16 mask part
transmitPartUsedDelta 32 mask delta
transmitPartLight 8 mask light
    ]]
    for name,key,ty,mode in declarations:gmatch('(%w+) (%w+) (%w+) (%w+)') do bind(name,key,ty,mode) end
end
function car:getDriverRegardlessOfTow()
    local driver=self:getDriver()
    if driver then return driver end
    if self.towedBy then return self.towedBy:getDriver() end
end
function car:updateDamageOverlayLater() if state(self) then self.doDamageOverlay=true end end
function car:setBraking(value)
    if not state(self) then return end
    self.braking=value
    if value and self:getBrakeSpeedBetweenUpdate()==0 then
        self.brakeBetweenUpdatesSpeed=self:getCurrentAbsoluteSpeedKmHour()
    end
end
function car:getSkinCount() return self:getScript():getSkinCount() end
function car:setSkinIndex(index)
    if state(self) and index>=0 and index<=self:getSkinCount() then self.skin=math.modf(index) end
end
function car:setRust(value) if state(self) then self.rust=float(math.max(0,math.min(1,value))) end end
function car:setColorHSV(hue,saturation,value)
    if state(self) then self.hue,self.saturation,self.brightness=float(hue),float(saturation),float(value) end
end
function car:setColor(value,saturation,hue) self:setColorHSV(hue,saturation,value) end
function part:setScriptPart(def)
    if state(self.owner) then self.scriptOverride,self.hasOverride=def,true end
end
function part:getInventoryItem() return self.installed end
function part:getEngineLoudness() return self.loudness or 0 end
function part:setEngineLoudness(value) self.loudness=float(value) end
function part:setContainerCapacity(value)
    if not state(self.owner) or not self:isContainer() then return end
    local inv=self:getItemContainer()
    if inv then inv:setCapacity(math.modf(value)) end
end
function part:setCondition(value)
    if not state(self.owner) then return end
    local n=math.max(0,math.min(100,(math.modf(value))))
    local old=self:getCondition()
    local driver=self.owner:getDriverRegardlessOfTow()
    if driver and ((old>60 and n<60 and n>40) or (old>40 and n<40)) then
        api.fire('OnVehicleDamageTexture',driver)
    end
    self[2]=n
    if self.installed then self.installed:setCondition(n,false) end
    self.owner:updateDamageOverlayLater()
    if n==0 and self:getId()=='lightbar' then self.owner:setLightbarSirenMode(0) end
    local spec=self:getScriptPart()
    if spec and spec.id=='TrailerTrunk' then self:setContainerCapacity(math.max(80,n)) end
end
local function assignCondition(p,item,quality,chance)
    local max=math.modf(float(100*quality))
    local risk=(item and item:getChanceToSpawnDamaged() or 30)+math.modf(chance)
    local value=100
    if (not item or risk>0) and ZombRand(100)<risk then
        if item then value=ZombRand(max-math.modf(max/2),max)
        else value=ZombRandFloat(max*.5,max) end
    end
    local condition=getSandboxOptions():getOptionByName('CarGeneralCondition'):getValue()
    local draw=ZombRandFloat
    if condition==1 then value=float(value-draw(value*.3,draw(value*.3,value*.9)))
    elseif condition==2 then value=float(value-draw(value*.1,value*.3))
    elseif condition==4 then value=float(value+draw(value*.2,value*.4))
    elseif condition==5 then value=float(value+draw(value*.5,value*.9)) end
    p:setCondition(value)
    if item then item:setCondition(p:getCondition(),false) end
end
function part:setGeneralCondition(item,quality,chance)
    if state(self.owner) and (not item or api.editablePreview(item)) then
        assignCondition(self,item,quality,chance)
    end
end
function car:setGeneralPartCondition(quality,chance)
    if state(self) then
        for _,p in ipairs(self.parts) do assignCondition(p,nil,quality,chance) end
    end
end
local mounted=setmetatable({},{__mode='k'})
local scale=VehiclePart.getNumberByCondition
local function suspension(p,item,cond)
    p:setSuspensionCompression(scale(item:getSuspensionCompression(),cond,.6))
    p:setSuspensionDamping(scale(item:getSuspensionDamping(),cond,.6))
end
function part:doInventoryItemStats(item,skill)
    if not state(self.owner) or (item and not api.editablePreview(item)) then return end
    local spec=self:getScriptPart()
    if item then
        local cond=item:getCondition()
        if self:isContainer() then
            local max=item:getMaxCapacity()
            if max>0 then
                self.maximum=max
                if spec and spec.container and spec.container.conditionAffectsCapacity then
                    max=math.modf(scale(max,cond,5))
                end
                self:setContainerCapacity(max)
            end
            self:setContainerContentAmount(item:getItemCapacity())
        end
        suspension(self,item,cond)
        local noise=item:getEngineLoudness()
        if noise>0 then self:setEngineLoudness(scale(noise,cond,10)) end
        self:setCondition(cond)
        self:setMechanicSkillInstaller(skill or 0)
        self:setDurability(item:getDurability())
    else
        self.maximum=nil
        if spec and spec.container then self:setContainerCapacity(math.max(0,spec.container.capacity)) end
        self:setMechanicSkillInstaller(0)
        self:setContainerContentAmount(0)
        self:setSuspensionCompression(0)
        self:setSuspensionDamping(0)
        self:setWheelFriction(0)
        self:setEngineLoudness(0)
    end
end
function car:updatePartStats()
    if not state(self) then return end
    self:setBrakingForce(0)
    local multiplier=getSandboxOptions():getOptionByName('ZombieAttractionMultiplier'):getValue()
    local noise=float(self:getScript():getEngineLoudness()*multiplier/2)
    local muffler=false
    for _,p in ipairs(self.parts) do
        local v=p:getInventoryItem()
        if v then
            local cond,skill=v:getCondition(),p:getMechanicSkillInstaller()
            if v:getBrakeForce()>0 then
                local f=scale(v:getBrakeForce(),cond,5)
                f=float(f+float(float(f/50)*skill))
                self:setBrakingForce(self:getBrakingForce()+f)
            end
            if v:getWheelFriction()>0 then
                local grip=scale(v:getWheelFriction(),cond,.2)
                p:setWheelFriction(math.min(float(2.3),float(grip+float(.1*skill))))
            end
            if v:getSuspensionCompression()>0 then suspension(p,v,cond) end
            if v:getEngineLoudness()>0 then
                p:setEngineLoudness(scale(v:getEngineLoudness(),cond,10))
                noise=float(noise*float(1+float(float(100-p:getEngineLoudness())/100)))
                muffler=true
            end
            p:setDurability(v:getDurability())
        end
    end
    if self:getEngine() then
        self:getVehicleEngine():setLoudness((math.modf(muffler and noise or float(noise*2))))
    end
end
function part:setInventoryItem(item,skill)
    local owner=self.owner
    if not state(owner) or not owner.parts:contains(self) then return end
    if item then
        if not api.editablePreview(item) or item:getContainer() or item:getWorldItem()
            or mounted[item] and mounted[item]~=self then return end
        if item:getCondition()==nil or not item.getSuspensionCompression then return end
    end
    if self.installed then mounted[self.installed]=nil end
    if item then mounted[item]=self end
    self.installed,self[3]=item,item~=nil
    self.installedWeight=item and item:getActualWeight() or nil
    self.charge=item and item:IsDrainable() and item:getCurrentUsesFloat() or nil
    self:doInventoryItemStats(item,skill)
    owner:updateTotalMass()
    owner:updateDamageOverlayLater()
    if self:isSetAllModelsVisible() then self:setAllModelsVisible(item~=nil) end
    owner:updatePartStats()
end
function part:callLuaVoid(name,a,b)
    local fn=api.scriptFunction(name)
    if fn then fn(a,b) end
end
function car:callLuaBoolean(name,...)
    local fn=api.scriptFunction(name)
    if fn then
        local result=fn(...)
        if type(result)=='boolean' then return result end
    end
end
function car:callLuaVoid(name,...)
    local fn=api.scriptFunction(name)
    if fn then fn(...) end
end
local function permitted(v,actor,p,key)
    if not v.parts:contains(p) then return false end
    local t=p:getTable(key)
    local fun=t and rawget(t,'test')
    return type(fun)=='string' and v:callLuaBoolean(fun,v,p,actor)==true
end
function car:canInstallPart(actor,p) return permitted(self,actor,p,'install') end
function car:canUninstallPart(actor,p) return permitted(self,actor,p,'uninstall') end
function car:findPassenger(actor)
    for _,slot in ipairs(self.seats) do if slot.character==actor then return slot end end
end
function car:getAnyRandomPart()
    local active={}
    for _,p in ipairs(self.parts) do if p:getCondition()~=0 then active[#active+1]=p end end
    if #active>0 then return active[1+ZombRand(#active)] end
end
function car:getModelScriptNameForPart(p,model)
    if model.file~=nil then return model.file end
    local v=p:getInventoryItem()
    local script=v and v:getScriptItem()
    local defs=script and script:getVehiclePartModels()
    if defs then
        for i=0,defs:size()-1 do
            local def=defs:get(i)
            if def.partId:lower()==p:getId():lower() and def.partModelId:lower()==model.id:lower() then
                return def.modelId
            end
        end
    end
end
function car:getModelInfoForPart(p)
    local s=state(self)
    if s and s.models then
        for _,row in ipairs(s.models) do if row.part==p then return row end end
    end
end
function car:setModelVisible(p,model,visible)
    local s=state(self)
    if not s or not self.parts:contains(p) then return end
    s.models=s.models or {}
    for i,row in ipairs(s.models) do
        if row.part==p and row.scriptModel==model then
            if visible then return row end
            table.remove(s.models,i)
            changed(self,64)
            p:setFlag(64)
            return
        end
    end
    if visible then
        local name=self:getModelScriptNameForPart(p,model)
        if not name then return end
        local row={part=p,scriptModel=model,modelScript=getScriptManager():getModelScript(name),
            wheelIndex=p:getWheelIndex()}
        s.models[#s.models+1]=row
        changed(self,64)
        p:setFlag(64)
        return row
    end
end
function part:setModelVisible(name,value)
    local model=self:getScriptModelById(name)
    if model then self.owner:setModelVisible(self,model,value) end
end
function part:setAllModelsVisible(value)
    local spec=self:getScriptPart()
    if spec and spec.models then
        for i=0,spec.models:size()-1 do self.owner:setModelVisible(self,spec.models:get(i),value) end
    end
end
function part:isInventoryItemUninstalled()
    local kinds=self:getItemType()
    return kinds~=nil and not kinds:isEmpty() and not self[3]
end
part.getPartId=part.getId
function part:hasDevicePower() return (self.owner:getBatteryCharge() or 0)>0 end
part.playerWithinBounds=api.scriptData.partBounds
function part:getDeviceData() return self.signalDevice end
function part:getChatElement() return self.chat end
function part:createSignalDevice()
    if state(self.owner) then
        self.signalDevice=self.signalDevice or DeviceData.new(self)
        self.chat=self.chat or ChatElement.new(self,5,'device')
        local d=state(self.owner).db
        if d and d.present then ZomboidRadio.getInstance():RegisterDevice(self) end
        return self.signalDevice
    end
end
function part:setDeviceData(data)
    if not state(self.owner) then return end
    if data then assert(api.localRadioData(data),'invalid radio data') end
    local old=self.signalDevice
    if old and old.cleanSoundsAndEmitter then old:cleanSoundsAndEmitter() end
    if old and old~=data then old:setParent(nil) end
    self.signalDevice=data or DeviceData.new(self)
    self.signalDevice:setParent(self)
    local d=state(self.owner).db
    if d and d.present then ZomboidRadio.getInstance():RegisterDevice(self) end
end
function part:getDelta() return self.signalDevice and self.signalDevice:getPower() or 0 end
function part:setDelta(n) if self.signalDevice then self.signalDevice:setPower(n) end end
function part:HasPlayerInRange() return self.inRange==true end
function part:AddDeviceText(line,r,g,b,guid,codes,distance,playerDistance)
    if type(r)=='string' then return api.radioPlayerText(self,line,r,g,b,guid,codes,distance,playerDistance) end
    local d=self.signalDevice
    if not d or not d:getIsTurnedOn() then return end
    if not ZomboidRadio.isStaticSound(line) then d:doReceiveSignal(distance) end
    if d:getDeviceVolume()>0 and codes~=nil then
        api.fire('OnDeviceText',guid,codes,self:getX(),self:getY(),self:getZ(),line,self)
    end
end
function part:updateSignalDevice()
    local d=self.signalDevice
    if d then
        if d:getIsTurnedOn() and self:isInventoryItemUninstalled() then d:setIsTurnedOn(false) end
        d:update(true,self:HasPlayerInRange())
        self.inRange=false
    end
end
local function easyUse()
    return getSandboxOptions():getOptionByName('VehicleEasyUse'):getValue()
end
function parts:shouldPartHaveNoItem(p)
    local kinds=p:getItemType()
    return kinds==nil or kinds:isEmpty()
end
function parts:initParts()
    if not state(self.owner) then return end
    for _,p in ipairs(self) do
        local name=p:getLuaFunction('init')
        if name then self:callLuaVoid(name,self.owner,p) end
    end
end
function parts:updatePart(p)
    if not state(self.owner) or not self:contains(p) then return false end
    p:updateSignalDevice()
    if p:getLight() and p:getId():find('Headlight',1,true) then
        p:setLightActive(self.owner:getHeadlightsOn()==true and p:getInventoryItem()~=nil
            and (self:getBatteryCharge() or 0)>0)
    end
    local name=p:getLuaFunction('update')
    if not name then return false end
    local clock=getGameTime()
    local age=float(clock:getWorldAgeHours())
    p:setLastUpdated(clock:checkHours(p:getLastUpdated() or -1,age))
    local minutes=float(float(age-p:getLastUpdated())*60)
    if minutes<1 then return false end
    p:setLastUpdated(age)
    self:callLuaVoid(name,self.owner,p,minutes)
    return true
end
function parts:update()
    local ran=false
    for _,p in ipairs(self) do
        if self:updatePart(p) then ran=true end
    end
    return ran
end
function car:updateParts()
    self:updateLastKnwnDriver()
    if self.parts:update() then self.brakeBetweenUpdatesSpeed=0 end
end
function car:shouldUpdateInMeta() return self:isAlarmActive() or self:isSirenActive() or self:isEngineRunning() end
function car:onEngineStateChanged(old,new,why)
    if not state(self) then return end
    local s=states()
    if new==s.Starting then self:setPreviouslyMoved(true)
    elseif new==s.Running then self:setNeedPartsUpdate(true)
    elseif new==s.ShuttingDown then
        local p=self:getHeater()
        if p then p:getModData().active=false end
    end
    self:transmitEngine()
end
function engine:setSmashed() self.quality=0 end
function engine:scriptReloaded()
    if self:isRunning() then
        local why=reasons().ScriptReloaded
        self:doShuttingDown(why)
        local previous=self.state
        self.state=states().Idle
        self:notifyListeners(previous,self.state,why)
    end
end
function engine:addToWorld()
    if self.state~=states().Idle then
        local script=self.owner:getScript()
        self.speed=script and script:getEngineIdleSpeed() or 1000
    end
end
function engine:getAutoStallReason() return reasons().EngineConditionLow end
function engine:shouldAutoStall()
    if not self.part or not self:isRunning() then return false end
    local condition=self.part:getCondition()
    return condition<50 and (condition<=0 or ZombRand(condition*4)==0)
end
function engine:shouldFailToStartDueToCold()
    if easyUse() or self.quality>=100 then return false end
    local temp=getClimateManager():getAirTemperatureForSquare(self.owner:getSquare())
    local loss=0
    if self.quality<65 and temp<=2 then loss=math.modf(math.min(30,float((2-temp)*2))) end
    return ZombRand(self.quality+50-loss)<=30
end
function engine:updateStarting()
    if (self.owner:getBatteryCharge() or 0)<float(.1) then self:doStartingFailedNoPower()
    elseif not self.owner:hasEnoughGasToRun() then self:doStartingFailed(reasons().EngineNotWorking)
    elseif self:shouldFailToStartDueToCold() then self:doStartingFailed(reasons().EngineQualityLow)
    elseif self.quality>0 and ZombRand(self.quality)~=0 then self:doStartingSuccess()
    else self:doRetryingStarting() end
end
function car:resumeRunningAfterLoad()
    if state(self) and self:isEngineWorking() then self:engineDoStartingSuccess() end
end
function car:tryStartEngine(withKey)
    if not state(self) then return end
    local driver=self:getDriver()
    if driver and driver.isBlockMovement and driver:isBlockMovement() then return end
    local p=self:getEngine()
    if not p then return end
    local allowed=easyUse() or self:isKeysInIgnition() or withKey or self:isHotwired()
    if p:getCondition()<=0 or self:getEngineQuality()<=0 then
        if allowed then
            self:getVehicleEngine():doStartingFailed(p:getCondition()<=0 and reasons().EngineConditionLow
                or reasons().EngineQualityLow)
        end
        return
    end
    if self:getEngineState()~=states().Idle then return end
    local slot=self:getBattery()
    local battery=slot and slot:getInventoryItem()
    if battery and battery:IsDrainable() then
        local charge=battery:getCurrentUsesFloat()
        battery:setCurrentUsesFloat(math.max(0,math.min(1,float(charge-float(.025)))))
        slot.charge=battery:getCurrentUsesFloat()
        if charge<=float(.1) then self:engineDoStartingFailedNoPower()
        elseif allowed then self:engineDoStarting() end
    end
end
function engine:emitAnimalFleeingWorldSound(level)
    getWorldSoundManager():addSoundRepeating(self.owner,self:getXi(),self:getYi(),self:getZi(),
        math.max(26,math.floor(level/6)),math.max(6,math.floor(level/3)),1)
end
function engine:updateWorldSounds()
    local modifier=getServerOptions():getDouble('CarEngineAttractionModifier') or .5
    local level=math.modf(self.loudness*self.speed/2500)
    level=math.modf(level*math.modf(1+math.min(self.speed,2000)/4000)*modifier)
    local manager,inv=getWorldSoundManager(),getGameTime():getInvMultiplier()
    local function emit(divisor,subtract)
        if subtract then
            local chance=math.modf((120*modifier-subtract)*inv)
            if chance>1 and ZombRand(chance)~=0 then return end
        end
        manager:addSoundRepeating(self.owner,self:getXi(),self:getYi(),self:getZi(),
            math.max(8,math.floor(level/divisor)),math.max(6,math.floor(level/3)),false,true)
    end
    emit(1,0) emit(2,85) emit(4,110) emit(6)
    self:emitAnimalFleeingWorldSound(level)
end
function engine:update()
    if not state(self.owner) then return end
    local now,s=getTimeInMillis(),states()
    if now-(self.checked or 0)>1000 then
        self.checked=now
        if self:shouldAutoShutDown() then self:shutOff(self:getAutoShutDownReason()) end
    end
    if self.state==s.Starting then self:updateStarting() end
    local elapsed=now-self.stamp
    if self.state==s.RetryingStarting and elapsed>2000 then self:doStarting()
    elseif self.state==s.StartingSuccess and elapsed>1500 then self:doRunning()
    elseif self.state==s.StartingFailed and elapsed>1500 then self:doIdle()
    elseif self.state==s.Stalling and elapsed>3000 then self:doIdle()
    elseif self.state==s.ShuttingDown and elapsed>2000 then self:doIdle() end
    if self.state~=s.Idle then self:updateWorldSounds() end
    if self:shouldAutoStall() then self:shutOff(self:getAutoStallReason()) end
end
-- Only private BaseVehicle instances can transfer ownership to an unloaded record.
do
local sound,virtual,manager=methods(),methods(),methods()
local function cue(self,field,fallback)
    local script=self:getScript()
    return script and script:getSounds()[field] or fallback
end
-- tools/vehicle_delegates.py
function sound:getX(...) return self.owner:getX(...) end
function sound:getY(...) return self.owner:getY(...) end
function sound:getZ(...) return self.owner:getZ(...) end
function sound:getXi(...) return self.owner:getXi(...) end
function sound:getYi(...) return self.owner:getYi(...) end
function sound:getZi(...) return self.owner:getZi(...) end
function sound:getScriptName(...) return self.owner:getScriptName(...) end
function sound:getScript(...) return self.owner:getScript(...) end
function sound:getEngineCondition(...) return self.owner:getEngineCondition(...) end
function sound:getEngineQuality(...) return self.owner:getEngineQuality(...) end
function sound:getEngineState(...) return self.owner:getEngineState(...) end
function sound:isEngineRunning(...) return self.owner:isEngineRunning(...) end
function sound:isEngineSounding(...) return self.owner:isEngineSounding(...) end
function sound:getEngineSpeed(...) return self.owner:getEngineSpeed(...) end
function sound:getTransmissionNumber(...) return self.owner:getTransmissionNumber(...) end
function sound:getCurrentSpeedKmHour(...) return self.owner:getCurrentSpeedKmHour(...) end
function sound:getMaxSpeed(...) return self.owner:getMaxSpeed(...) end
function sound:hasAlarm(...) return self.owner:hasAlarm(...) end
function sound:isAlarmActive(...) return self.owner:isAlarmActive(...) end
function sound:isAlarmSoundOn(...) return self.owner:isAlarmSoundOn(...) end
function sound:isAlarmSounding(...) return self.owner:isAlarmSounding(...) end
function sound:isBrakePedalPressed(...) return self.owner:isBrakePedalPressed(...) end
function sound:isGasPedalPressed(...) return self.owner:isGasPedalPressed(...) end
function sound:getRoadMaterial(...) return self.owner:getRoadMaterial(...) end
function sound:getChosenAlarmSound(...) return self.owner:getChosenAlarmSound(...) end
function sound:isBackupBeeperSounding(...) return self.owner:isBackupBeeperSounding(...) end
function sound:isDoorAlarmSounding(...) return self.owner:isDoorAlarmSounding(...) end
function sound:hasHorn(...) return self.owner:hasHorn(...) end
function sound:isHornSounding(...) return self.owner:isHornSounding(...) end
function sound:isAnyListenerInside(...) return self.owner:isAnyListenerInside(...) end
function sound:isSirenActive(...) return self.owner:isSirenActive(...) end
function sound:isSirenSounding(...) return self.owner:isSirenSounding(...) end
function sound:getSirenStartTime(...) return self.owner:getSirenStartTime(...) end
function sound:setSirenStartTime(...)
    if self.owner.setSirenStartTime then return self.owner:setSirenStartTime(...) end
end
function sound:hasLightbar(...) return self.owner:hasLightbar(...) end
function sound:getLightbarSirenModeObject(...) return self.owner:getLightbarSirenModeObject(...) end
function sound:getMaxWheelSteering(...) return self.owner:getMaxWheelSteering(...) end
function sound:getMinWheelSkid(...) return self.owner:getMinWheelSkid(...) end
function sound:isAnyTireMissing(...) return self.owner:isAnyTireMissing(...) end
function sound:getEngineSound() return cue(self,"engine","VehicleEngineDefault") end
function sound:getEngineStartSound() return cue(self,"engineStart","VehicleStarted") end
function sound:getEngineTurnOffSound() return cue(self,"engineTurnOff","VehicleTurnedOff") end
function sound:getHandBrakeSound() return cue(self,"handBrake","VehicleHandBrake") end
function sound:getIgnitionFailSound() return cue(self,"ignitionFail","VehicleFailingToStart") end
function virtual:getSquare() return nil end
function virtual:getBrakeSpeedBetweenUpdate() return 0 end
function virtual:getCurrentSpeedKmHour() return 0 end
function virtual:isBrakePedalPressed() return false end
function virtual:isGasPedalPressed() return false end
function virtual:isBackupBeeperSounding() return false end
function virtual:isDoorAlarmSounding() return false end
function virtual:isHornSounding() return false end
function virtual:isAnyListenerInside() return false end
function virtual:getMaxWheelSteering() return 0 end
function virtual:getMinWheelSkid() return 0 end
function virtual:isAnyTireMissing() return false end
VehicleSounds={new=function()
    local owner=setmetatable({parameters=FMODParameterList.new()},sound)
    owner.sounds=api.vehicleSoundControls(owner)
    return owner
end}
function sound:setOwner(owner) self.owner=owner end
function sound:getOwner() return self.owner end
function sound:getFMODParameters() return api.vehicleSoundParameters(self,self.parameters) end
function sound:startEvent(id,clip,remote,used)
    api.vehicleSoundEvent(self,'startEventInstance',id,clip,remote,used)
end
function sound:stopEvent(id,clip,remote,used)
    api.vehicleSoundEvent(self,'stopEventInstance',id,clip,remote,used)
end
function sound:getVehicleSoundEmitter()
    self.emitter=self.emitter or DummySoundEmitter.new()
    return self.emitter
end
function sound:getIgnitionFailNoPowerSound()
    return cue(self,"ignitionFailNoPower","VehicleIgnitionFailDefault")
end
function sound:isCombinedWithEngineSound(value)
    return value~=nil and value:find("%S")~=nil and value==self:getEngineSound()
end
function sound:isListenerInRange(radius)
    local d=FMODParameterUtils.getClosestListenerDistanceSquared(self:getX(),self:getY(),self:getZ())
    return d<float(radius*radius)
end
function sound:update()
    for _,member in ipairs(self.sounds) do member:update() end
    local emitter=self.emitter
    if emitter and (self:getEngineState()~=states().Idle or not emitter:isEmpty()) then
        self:getFMODParameters():update()
        emitter:setPos(self:getX(),self:getY(),self:getZ())
        emitter:tick()
    end
end
function sound:remove()
    if self.emitter then
        for _,member in ipairs(self.sounds) do member:remove() end
        self.emitter:stopAll()
        SoundManager.instance:unregisterEmitter(self.emitter)
        self.emitter=nil
    end
end
function car:getVehicleSounds() return self.vehicleSounds end
function car:setVehicleSounds(value)
    if not state(self) then return end
    if self.vehicleSounds~=value and self.vehicleSounds then self.vehicleSounds:remove() end
    self.vehicleSounds=value
    if value then value:setOwner(self) end
end
function car:getVehicleSoundEmitter()
    if self.vehicleSounds then return self.vehicleSounds:getVehicleSoundEmitter() end
end
function car:isListenerInRange(radius) return isServer() or sound.isListenerInRange(self,radius) end
function car:isEngineSounding()
    if not self:isListenerInRange(200) then return false end
    local engineState,mode=self:getEngineState(),states()
    if engineState==mode.StartingSuccess and self.vehicleSounds then
        return self.vehicleSounds:isCombinedWithEngineSound(self.vehicleSounds:getEngineStartSound())
    end
    return engineState==mode.Running
end
function car:isAlarmSounding() return self:isListenerInRange(500) and self:isAlarmSoundOn() end
function car:isBrakePedalPressed() return self:getStoplightsOn()==true end
function car:isGasPedalPressed() return self:getThrottle()>0 end
function car:getLightbarLightsMode() return self:getLightbarLightsModeObject():get() end
function car:getMaxWheelSteering()
    local script,result=self:getScript(),0
    if script and self.wheelInfo then
        for i=1,script:getWheelCount() do
            local wheel=self.wheelInfo[i]
            if wheel then result=math.max(result,math.abs(wheel.steering)) end
        end
    end
    return result
end
function car:getMinWheelSkid()
    local script,result=self:getScript(),1
    if not script then return 0 end
    for i=1,script:getWheelCount() do
        local wheel=self.wheelInfo and self.wheelInfo[i]
        if wheel then result=math.min(result,wheel.skidInfo) end
    end
    return result
end
function car:isAnyTireMissing()
    local script=self:getScript()
    if script then
        for i=0,script:getWheelCount()-1 do
            local wheel=script:getWheel(i)
            local tire=self:getPartById("Tire"..(wheel.getId and wheel:getId() or wheel.id))
            if not tire or not tire:getInventoryItem() then return true end
        end
    end
    return false
end
local function material() return api.enumClass('zombie.audio.parameters.ParameterVehicleRoadMaterial$Material') end
function car:getRoadMaterial()
    local square,m=self:getSquare(),material()
    if not square then return m.Concrete end
    local world=state(self) and state(self).cell or getCell()
    if world and world:gridSquareIsSnow(self:getXi(),self:getYi(),self:getZi()) then return m.Snow end
    local all,base=square:getObjects(),nil
    for i=0,all:size()-1 do
        local obj=all:get(i)
        local sprite=obj and obj:getSprite()
        if sprite then
            if not base and sprite:getProperties():has(IsoFlagType.solidfloor) then base=sprite end
            if (sprite:getName() or ""):find("^industry_railroad_") then return m.Railroad end
        end
    end
    local name=base and base:getName()
    if not name then return m.Concrete end
    local natural=tonumber(name:match("blends_natural_01_(%d+)$"))
    if natural==5 or natural==6 or natural==7 or natural==0 then return m.Sand end
    if natural==64 or natural==69 or natural==70 or natural==71 then return m.Dirt end
    if name:find("^blends_natural_01") then return m.Grass end
    local paving=tonumber(name:match("blends_street_01_(%d+)$"))
    if paving==48 or paving==53 or paving==54 or paving==55 then return m.Gravel end
    local tile=tonumber(name:match("^floors_interior_tilesandwood_01_(%d+)$"))
    if tile then return tile>40 and tile<48 and m.Wood or m.Concrete end
    if name:find("^carpentry_02_") then return m.Wood end
    if name:find("interior_carpet_",1,true) then return m.Carpet end
    return square:getPuddlesInGround()>.1 and m.Puddle or m.Concrete
end
ParameterVehicleRoadMaterial=ParameterVehicleRoadMaterial or {}
ParameterVehicleRoadMaterial.getMaterial=car.getRoadMaterial
function parts:addToWorld()
    local v=self.owner
    local s=state(v)
    if not s or not s.db or not s.db.present or v.parts~=self or s.unloaded then return end
    local sq=v:getSquare()
    for _,p in ipairs(self) do
        if p.owner==v then
            local bag=p:getItemContainer()
            if api.isScratchContainer(bag) and api.scratchSquare(sq) and sq:getCell()==s.cell then
                bag.square=sq
                bag:addItemsToProcessItems()
            end
            if p:getDeviceData() then ZomboidRadio.getInstance():RegisterDevice(p) end
        end
    end
end
function parts:removeFromWorld()
    local v=self.owner
    local s=state(v)
    if not s or v.parts~=self or s.unloaded or unloaded[v] then return end
    for _,p in ipairs(self) do
        if p.owner==v then
            local bag=p:getItemContainer()
            if api.isScratchContainer(bag) then
                local sq=bag:getSourceGrid()
                if api.scratchSquare(sq) and sq:getCell()==s.cell then bag:removeItemsFromProcessItems() end
                bag.square=nil
            end
            if p:getDeviceData() then
                p:getDeviceData():cleanSoundsAndEmitter()
                ZomboidRadio.getInstance():UnRegisterDevice(p)
            end
        end
    end
end
function parts:setOwner(owner)
    local old=self.owner
    if old==owner or not state(old) or not state(owner) then return end
    self.owner=owner
    for _,p in ipairs(self) do
        p.owner=owner
        local storage=p:getItemContainer()
        if storage then
            local parent
            if not unloaded[owner] then parent=owner end
            storage:setParent(parent)
            storage.square=owner:getSquare()
        end
        if p.engine then
            p.engine.owner=owner
            p.engine:replaceListener(old,owner)
        end
    end
end
function car:adoptParts(value)
    if not state(self) or not value or not unloaded[value:getOwner()] then return end
    if value:getScript()~=self:getScript() then return end
    value:setOwner(self)
    self.parts=value
end
function virtual:getScript() return self.definition end
function virtual:getDriver() return nil end
virtual.getDriverRegardlessOfTow=virtual.getDriver
for _,method in ipairs({
    "getX","getY","getZ","getXi","getYi","getZi","getId","getSqlId","getScriptName","getParts",
    "getPartCount","getPartByIndex","getPartById","getPartByPartId","getPartIndex","getTrunkDoorPart",
    "getTrunkPart","getTrailerTrunkPart","getNumberOfPartsWithContainers","getHeater","getBattery",
    "getEngine","getGasTank","getGasRemaining","hasEnoughGasToRun","getLightbarLightsModeObject",
    "getLightbarLightsMode","getLightbarSirenModeObject","getLightbarSirenMode","getBatteryCharge",
    "getHeadlightsOn","windowsOpen","setEngineFeature","isEngineWorking","getEngineCondition",
    "getVehicleSounds","getVehicleSoundEmitter","isEngineSounding","isAlarmActive","isAlarmSoundOn",
    "isAlarmSounding","getChosenAlarmSound","hasAlarm","hasHorn","hasSiren","hasLightbar",
    "getSirenStartTime","setSirenStartTime","sirenShutoffTimeExpired"
}) do virtual[method]=car[method] end
virtual.isListenerInRange=sound.isListenerInRange
function virtual:getVehicleEngine()
    if self:getEngine() then self.absent=nil end
    return car.getVehicleEngine(self)
end
function virtual:getEngineQuality() return self:getVehicleEngine():getQuality() end
function virtual:getEngineState() return self:getVehicleEngine():getState() end
function virtual:isEngineRunning() return self:getVehicleEngine():isRunning() end
function virtual:getEngineSpeed() return self:getVehicleEngine():getSpeed() end
function virtual:getTransmissionNumber() return TransmissionNumber.N:getIndex() end
function virtual:getMaxSpeed() return self.definition and self.definition.maxSpeed or 0 end
function virtual:getRoadMaterial() return material().Concrete end
function virtual:setLightbarSirenMode(mode) self.lightbarSirenMode:set(mode) end
function virtual:setLightbarLightsMode(mode) self.lightbarLightsMode:set(mode) end
function virtual:isSirenActive()
    return self:hasSiren() and self.lightbarSirenMode:isEnable() and (self:getBatteryCharge() or 0)>0
end
function virtual:isSirenSounding() return self:isListenerInRange(500) and self:isSirenActive() end
function virtual:onVehicleAlarmEvent(event)
    local keys=api.enumClass("zombie.vehicles.VehicleAlarmEvent")
    if event==keys.LIGHTS_ON then self.headlights=true
    elseif event==keys.LIGHTS_OFF then self.headlights=false end
end
function virtual:onEngineStateChanged(old,new,reason)
    self.engineChange={from=old,to=new,reason=reason}
end
function virtual:shouldUpdateInMeta()
    return self:isAlarmActive() or self:isSirenActive() or self:isEngineRunning()
end
function virtual:updateWorldSounds()
    local now=getTimeInMillis()
    if now-self.lastSound<1000 then return end
    self.lastSound=now
    if self:isSirenSounding() and getSandboxOptions():getOptionByName('SirenEffectsZombies'):getValue() then
        getWorldSoundManager():addSoundRepeating(self,self:getXi(),self:getYi(),self:getZi(),100,60,false,true)
    end
end
function virtual:update()
    if not unloaded[self] then return end
    self.parts:update()
    self:getVehicleEngine():update()
    self.vehicleSounds:update()
    self.vehicleAlarm:update()
    self:updateWorldSounds()
end
-- Physical changes are applied only after reattaching the script-owned parts.
function virtual:updateTotalMass() self.reweigh=true end
function virtual:updatePartStats() self.recalculate=true end
function virtual:updateDamageOverlayLater() self.redraw=true end
function virtual:transmitPartLight(p)
    if unloaded[self] and p:getOwner()==self and self.parts:contains(p) then self.lightChanged=true end
end
function virtual:setModelVisible(p,model,show)
    local changes=self.models[p] or {}
    self.models[p]=changes
    changes[model]=show
end
VirtualVehicle={new=function() return setmetatable({},virtual) end}
function virtual:set(v)
    local source=state(v)
    if not source or source.unloaded or unloaded[self] or unloaded[v] then return false end
    self.vehicle,self.id,self.sqlId=v,v:getId(),v:getSqlId()
    self.x,self.y,self.z=v:getX(),v:getY(),v:getZ()
    self.script,self.definition=v:getScriptName(),v:getScript()
    self.headlights=v:getHeadlightsOn()
    self.lightbarLightsMode,self.lightbarSirenMode=v:getLightbarLightsModeObject(),v:getLightbarSirenModeObject()
    self.sirenStart,self.vehicleAlarm=v:getSirenStartTime(),v:getVehicleAlarmObject()
    self.models,self.reweigh,self.redraw,self.lastSound={},false,false,getTimeInMillis()
    self.recalculate,self.lightChanged=false,false
    self.absent=nil
    unloaded[self]=v
    previews[self]={cell=source.cell}
    source.unloaded=self
    self.vehicleAlarm:setOwner(self)
    self.vehicleAlarm:setListener(self)
    self.parts=v:getParts()
    self.parts:setOwner(self)
    self.vehicleSounds=v:getVehicleSounds() or VehicleSounds.new()
    self.vehicleSounds:setOwner(self)
    return true
end
function virtual:removeFromMeta(target)
    local original=unloaded[self]
    if not original then return end
    if target==nil then self.vehicleSounds:remove() end
    local v=target or original
    if not state(v) or state(v).cell~=state(original).cell or v:getScript()~=self.definition then return false end
    if v~=original and (state(v).db or state(original).db) then return false end
    state(original).unloaded=nil
    v:adoptParts(self.parts)
    v:setHeadlightsOnSilently(self.headlights)
    v:setLightbarLightsMode(self:getLightbarLightsMode())
    v:setLightbarSirenMode(self:getLightbarSirenMode())
    v:setSirenStartTime(self.sirenStart)
    v:setVehicleSounds(self.vehicleSounds)
    v:setVehicleAlarm(self.vehicleAlarm)
    if self.reweigh then v:updateTotalMass() end
    if self.recalculate then v:updatePartStats() end
    if self.lightChanged then changed(v,8) end
    if self.redraw then v:updateDamageOverlayLater() end
    for p,changes in pairs(self.models) do
        for model,show in pairs(changes) do v:setModelVisible(p,model,show) end
    end
    unloaded[self],previews[self]=nil,nil
    return true
end
function virtual:stopUpdatingInMeta()
    if self:removeFromMeta(self.vehicle) then
        self.vehicleSounds:remove()
        return true
    end
    return false
end
local active
VirtualVehicleManager={getInstance=function()
    if not active then active=setmetatable({vehicles=ArrayList.new()},manager) end
    return active
end}
function manager:shouldAddToMeta(v) return state(v)~=nil and not unloaded[v] and not state(v).unloaded end
function manager:addToMeta(v)
    if not self:shouldAddToMeta(v) then return end
    local entry=VirtualVehicle.new()
    if entry:set(v) then self.vehicles:add(entry) end
end
function manager:removeFromMeta(v)
    if not state(v) then return end
    for i=0,self.vehicles:size()-1 do
        local entry=self.vehicles:get(i)
        if unloaded[entry]==v then
            if entry:removeFromMeta(v) then self.vehicles:remove(i) end
            break
        end
    end
end
function manager:update()
    if self.busy or self.vehicles:isEmpty() then return end
    self.busy=true
    local pending=ArrayList.new()
    pending:addAll(self.vehicles)
    for i=0,pending:size()-1 do
        local entry=pending:get(i)
        if unloaded[entry] then
            entry:update()
            if unloaded[entry] and not entry:shouldUpdateInMeta() and entry:stopUpdatingInMeta() then
                self.vehicles:remove(entry)
            end
        end
    end
    self.busy=false
end
function manager:Reset()
    for i=0,self.vehicles:size()-1 do self.vehicles:get(i):removeFromMeta(nil) end
    self.vehicles:clear()
end
local replace=api.replaceTime
function api.replaceTime(values)
    replace(values)
    if active and not GameTime.isGamePaused() then active:update() end
end
end
do
    local abs,min,max,floor=math.abs,math.min,math.max,math.floor
    local function axis(v)
        local q=v.pose or {0,0,0,1}
        local x,y,z,w=q[1],q[2],q[3],q[4]
        local n=2/(x*x+y*y+z*z+w*w)
        return float(1-n*(y*y+z*z)),float(n*(x*y-z*w)),float(n*(x*z+y*w)),
            float(n*(x*y+z*w)),float(1-n*(x*x+z*z)),float(n*(y*z-x*w)),
            float(n*(x*z-y*w)),float(n*(y*z+x*w)),float(1-n*(x*x+y*y))
    end
    local function dot(a,b,c,x,y,z) return float(float(float(a*x)+float(b*y))+float(c*z)) end
    local function height(v) return v.physicsHeight or float(v.z*2.44949) end
    -- Column-vector coordinates. A private cell has no Bullet origin shift.
    -- A vehicle pose uses X, height, Y in physics coordinates.
    local transform=methods()
    local function writeBasis(m,a,b,c,d,e,f,g,h,i)
        m[1],m[2],m[3],m[4],m[5],m[6],m[7],m[8],m[9]=a,b,c,d,e,f,g,h,i
    end
    Transform={}
    function Transform.new(source)
        local t=setmetatable({basis={},origin=Vector3f.new()},transform)
        if source then t:set(source) else t:setIdentity() end
        return t
    end
    function transform:getOrigin() return self.origin end
    function transform:setIdentity()
        writeBasis(self.basis,1,0,0,0,1,0,0,0,1)
        self.origin:set(0)
    end
    function transform:set(other)
        local b=other.basis or other
        if other.basis then
            writeBasis(self.basis,unpack(b,1,9))
            self.origin:set(other.origin)
        elseif b[16] then
            writeBasis(self.basis,b[1],b[5],b[9],b[2],b[6],b[10],b[3],b[7],b[11])
            self.origin:set(b[13],b[14],b[15])
        else
            writeBasis(self.basis,unpack(b,1,9))
            self.origin:set(0)
        end
    end
    function transform:getMatrix(out)
        local b,o=self.basis,self.origin
        out[1],out[2],out[3],out[4]=b[1],b[4],b[7],0
        out[5],out[6],out[7],out[8]=b[2],b[5],b[8],0
        out[9],out[10],out[11],out[12]=b[3],b[6],b[9],0
        out[13],out[14],out[15],out[16]=o.x,o.y,o.z,1
        return out
    end
    local function apply(b,v,x,y,z)
        local u,w,t=v.x,v.y,v.z
        v:set(dot(b[1],b[2],b[3],u,w,t)+x,dot(b[4],b[5],b[6],u,w,t)+y,
            dot(b[7],b[8],b[9],u,w,t)+z)
    end
    function transform:transform(v)
        local o=self.origin
        apply(self.basis,v,o.x,o.y,o.z)
    end
    function transform:inverse(src)
        if src then self:set(src) end
        local b,o=self.basis,self.origin
        b[2],b[4],b[3],b[7],b[6],b[8]=b[4],b[2],b[7],b[3],b[8],b[6]
        o:set(-o.x,-o.y,-o.z)
        apply(b,o,0,0,0)
    end
    local function unit(x,y,z)
        local n=math.sqrt(x*x+y*y+z*z)
        assert(n>0 and n<math.huge,'degenerate basis')
        return x/n,y/n,z/n
    end
    function transform:getRotation(out)
        local m=self.basis
        local a,d,g=unit(m[1],m[4],m[7])
        local b,e,h=unit(m[2],m[5],m[8])
        local c,f,i=unit(m[3],m[6],m[9])
        local x,y,z,w
        if a+e+i>=0 then
            local s=2*math.sqrt(1+a+e+i)
            x,y,z,w=(h-f)/s,(c-g)/s,(d-b)/s,s/4
        elseif a>=e and a>=i then
            local s=2*math.sqrt(1+a-e-i)
            x,y,z,w=s/4,(b+d)/s,(c+g)/s,(h-f)/s
        elseif e>i then
            local s=2*math.sqrt(1+e-a-i)
            x,y,z,w=(b+d)/s,s/4,(h+f)/s,(c-g)/s
        else
            local s=2*math.sqrt(1+i-a-e)
            x,y,z,w=(c+g)/s,(h+f)/s,s/4,(d-b)/s
        end
        out.x,out.y,out.z,out.w=float(x),float(y),float(z),float(w)
        return out
    end
    function transform:setRotation(q)
        local n=q.x*q.x+q.y*q.y+q.z*q.z+q.w*q.w
        assert(n>0 and n<math.huge,'invalid quaternion')
        writeBasis(self.basis,axis({pose={q.x,q.y,q.z,q.w}}))
    end
    function transform:equals(other)
        if type(other)~='table' or other.equals~=transform.equals then return false end
        for i=1,9 do if self.basis[i]~=other.basis[i] then return false end end
        local a,b=self.origin,other.origin
        return a.x==b.x and a.y==b.y and a.z==b.z
    end
    local function pooled(name,make)
        local pool,allocated=nil,0
        local function makeObject()
            allocated=allocated+1
            return make()
        end
        local function shared()
            if not pool then pool=ObjectPool.new(makeObject,'BaseVehicle.'..name) end
            return pool
        end
        BaseVehicle['alloc'..name]=function() return shared():alloc() end
        BaseVehicle['release'..name]=function(v) shared():release(v) end
    end
    pooled('Quaternionf',function() return {x=0,y=0,z=0,w=1} end)
    pooled('Transform',Transform.new)
    pooled('Vector2f',function() return Vector2f.new() end)
    pooled('Vector3f',function() return Vector3f.new() end)
    function BaseVehicle.allocVector2() return Vector2ObjectPool.get():alloc() end
    function BaseVehicle.releaseVector2(v) Vector2ObjectPool.get():release(v) end
    pooled('Vector3',function() return Vector3.new() end)
    pooled('Vector4f',function() return {x=0,y=0,z=0,w=1} end)
    pooled('Matrix4f',function()
        local m={}
        for x=0,3 do for y=0,3 do m['m'..x..y]=x==y and 1 or 0 end end
        return m
    end)
    function car:getWorldTransform(out)
        local s=state(self)
        if s and s.transform then out:set(s.transform)
        else
            writeBasis(out.basis,axis(self))
            out.origin:set(self.x,height(self),self.y)
        end
        return out
    end
    function car:getDebugZ()
        return cabin.height(self:getWorldTransform(Transform.new()))
    end
    function car:setWorldTransform(input)
        local s=state(self)
        if not s then return end
        local t=Transform.new(input)
        local q=t:getRotation(BaseVehicle.allocQuaternionf())
        self.pose={q.x,q.y,q.z,q.w}
        BaseVehicle.releaseQuaternionf(q)
        s.transform=t
        self.polyDirty=true
    end
    function car:getWorldPos(x,y,z,out)
        if type(x)=='table' then x,y,z,out=x.x,x.y,x.z,y end
        local frame=self:getWorldTransform(BaseVehicle.allocTransform())
        local o=frame.origin
        local ox,oy,oz=o.x,o.z,float(o.y/float(2.44949))
        o:set(0)
        out=out or Vector3f.new()
        out:set(x,y,z)
        frame:transform(out)
        BaseVehicle.releaseTransform(frame)
        return out:set(ox+out.x,oy+out.z,oz+out.y)
    end
    function car:getLocalPos(x,y,z,out)
        if type(x)=='table' then x,y,z,out=x.x,x.y,x.z,y end
        -- Stock area queries project onto the ground before applying the inverse.
        local frame=self:getWorldTransform(BaseVehicle.allocTransform())
        frame:inverse()
        out=out or Vector3f.new()
        out:set(x,0,y)
        frame:transform(out)
        BaseVehicle.releaseTransform(frame)
        return out
    end
    function car:getForwardVector(out)
        local a,b,c,d,e,f,g,h,i=axis(self)
        return out:set(c,f,i)
    end
    function car:getUpVector(out)
        local a,b,c,d,e,f,g,h,i=axis(self)
        return out:set(b,e,h)
    end
    function car:getUpVectorDot()
        local _,_,_,_,e=axis(self)
        return e
    end
    function car:setAngles(x,y,z)
        if not state(self) then return end
        if math.modf(x)==math.modf(self:getAngleX()) and math.modf(y)==math.modf(self:getAngleY())
            and z==math.modf(self:getAngleZ()) then return end
        x,y,z=math.rad(x)/2,math.rad(y)/2,math.rad(z)/2
        local a,b,c=math.sin(x),math.sin(y),math.sin(z)
        local d,e,f=math.cos(x),math.cos(y),math.cos(z)
        self.pose={float(a*e*f+d*b*c),float(d*b*f-a*e*c),float(d*e*c+a*b*f),float(d*e*f-a*b*c)}
        local frame=state(self).transform
        if frame then writeBasis(frame.basis,axis(self)) end
        self.polyDirty=true
    end
    local function angles(v)
        local a,b,c,d,e,f,g,h,i=axis(v)
        return float(math.deg(math.atan2(-f,i))),float(math.deg(math.asin(min(1,max(-1,c))))),
            float(math.deg(math.atan2(-b,a)))
    end
    function car:getAngleX() return (angles(self)) end
    function car:getAngleY() local _,y=angles(self) return y end
    function car:getAngleZ() local _,_,z=angles(self) return z end
    local function vector(out,x,y)
        out=out or Vector2.new()
        out:set(x,y)
        return out
    end
    local function area(v,id)
        local script=id and v:getScript()
        if script then return script:getAreaById(id) end
    end
    function car:areaPositionWorld(a,out)
        if not a then return end
        local p=self:getWorldPos(a.x,0,a.y)
        return vector(out,p.x,p.y)
    end
    function car:areaPositionLocal(a,out)
        local p=self:areaPositionWorld(a,out)
        if not p then return end
        local v=self:getLocalPos(p.x,p.y,0)
        return vector(p,v.x,v.z)
    end
    function car:getAreaCenter(id,out) return self:areaPositionWorld(area(self,id),out) end
    function car:areaPositionWorld4PlayerInteract(a,out)
        local script=self:getScript()
        if not script or not a then return end
        local e,c=script:getExtents(),script:getCenterOfMassOffset()
        local p=self:areaPositionWorld(a,out)
        local v=self:getLocalPos(p.x,p.y,0)
        if abs(a.x-c.x)<=e.x/2 then v.z=float(v.z+(a.y>0 and -0.3 or 0.3)*a.h)
        else v.x=float(v.x+(a.x>0 and -0.3 or 0.3)*a.w) end
        self:getWorldPos(v,v)
        return vector(p,v.x,v.y)
    end
    function car:getFacingPosition(x,y,z,out)
        if type(x)=='table' then x,y,z,out=x:getX(),x:getY(),x:getZ(),y end
        local script=self:getScript()
        if not script then return end
        local e,c=script:getExtents(),script:getCenterOfMassOffset()
        local p=self:getLocalPos(x,y,z)
        local u,v=0,0
        if abs(p.z-c.z)<=e.z/2 then v=p.z
        elseif abs(p.x-c.x)<=e.x/2 then u=p.x end
        self:getWorldPos(u,0,v,p)
        return vector(out,p.x,p.y)
    end
    function car:isInArea(id,x,y)
        local a=area(self,id)
        if not a or not x then return false end
        local extra=0
        if type(x)=='table' then
            if x.getX then x,y=x:getX(),x:getY()
            else x,y,extra=x.x,x.y,0.01 end
        end
        local center=self:areaPositionLocal(a)
        local p=self:getLocalPos(x,y,self.z)
        local w,h=float((a.w+extra)/2),float((a.h+extra)/2)
        return p.x>=float(center.x-w) and p.x<float(center.x+w) and p.z>=float(center.y-h) and p.z<float(center.y+h)
    end
    function car:getAreaDist(id,x,y,z)
        local a=area(self,id)
        if not a then return 999 end
        if type(x)=='table' then x,y,z=x:getX(),x:getY(),self.z end
        local p=self:getLocalPos(x,y,z)
        return float(abs(p.x+abs(a.x-a.w/2))+abs(p.z+abs(a.y-a.h/2)))
    end
    function car:getPassengerPosition(index,id)
        local spec=self:getScriptPassenger(index)
        if spec then return spec:getPositionById(id) end
    end
    function car:getPassengerAnim(index,id)
        local spec=self:getScriptPassenger(index)
        if spec then for i=0,spec.anims:size()-1 do
            local a=spec.anims:get(i)
            if a.id==id then return a end
        end end
    end
    function car:getPassengerSwitchSeat(index,k)
        local spec=self:getScriptPassenger(index)
        if spec and k>=0 and k<spec.switchSeats:size() then return spec.switchSeats:get(k) end
    end
    local function offset(v,index)
        local seat=v:getPassenger(index)
        if not seat then return end
        if seat.offset then return seat.offset end
        local p=v:getPassengerPosition(index,seat.position or 'inside')
        return p and p.offset or Vector3f.new()
    end
    local function modelPoint(v,x,y,z,out)
        local script=v:getScript()
        local m=script and script:getModelOffset()
        if not m then return end
        out=out or Vector3f.new()
        return out:set(m.x+x,m.y+y,m.z+z)
    end
    function car:getPassengerLocalPos(seat,out)
        local p=offset(self,seat)
        if p then return modelPoint(self,p.x,p.y,p.z,out) end
    end
    function car:getPassengerPositionWorldPos(x,y,z,out)
        if type(x)=='table' then x,y,z,out=x.offset.x,x.offset.y,x.offset.z,y end
        local p=modelPoint(self,x,y,z,out)
        if not p then return end
        self:getWorldPos(p,p)
        p.z=floor(self.z)
        return p
    end
    function car:getPassengerWorldPos(seat,out)
        local p=offset(self,seat)
        if p then return self:getPassengerPositionWorldPos(p.x,p.y,p.z,out) end
    end
    function car:getPassengerArea(index)
        local spec=self:getScriptPassenger(index)
        if spec then return spec.area end
    end
    function car:getPassengerSwitchSeatCount(index)
        local spec=self:getScriptPassenger(index)
        return spec and spec.switchSeats:size() or -1
    end
    local function switch(v,from,to)
        for i=0,v:getPassengerSwitchSeatCount(from)-1 do
            local s=v:getPassengerSwitchSeat(from,i)
            if s.seat==to then
                local part=v:getPartForSeatContainer(to)
                if part and part:getInventoryItem() then return s end
            end
        end
    end
    function car:getSwitchSeat(from,to) return switch(self,from,to) end
    function car:getSwitchSeatAnimName(from,to)
        local s=switch(self,from,to)
        if s then return s.anim end
    end
    function car:getSwitchSeatAnimRate(from,to)
        local s=switch(self,from,to)
        return s and s.rate or 0
    end
    function car:setCharacterPositionToAnim(actor,index,id)
        local private=state(self)
        if not private or not actor or not actor.getCell or actor:getCell()~=private.cell then return end
        local anim=self:getPassengerAnim(index,id)
        if not anim then return end
        if self:getCharacter(index)==actor then
            local seat=self:getPassenger(index)
            seat.offset=(seat.offset or Vector3f.new()):set(anim.offset.x,anim.offset.y,anim.offset.z)
        elseif actor.setX and actor.setY and actor.setZ then
            local p=self:getWorldPos(anim.offset)
            actor:setX(p.x)
            actor:setY(p.y)
            actor:setZ(0)
        end
    end
    function car:getAllSeatParts(results)
        results=results or ArrayList.new()
        results:clear()
        for i=1,self:getMaxPassengers() do results:add(nil) end
        for i=0,self:getPartCount()-1 do
            local p=self:getPartByIndex(i)
            local n=p:getContainerSeatNumber()
            if n>=0 and n<results:size() then results:set(n,p) end
        end
        return results
    end
    function car:getEnterSeatDistance(index,x,y)
        local pos=self:getPassengerPosition(index,'outside') or self:getPassengerPosition(index,'outside2')
        if not pos then return -1 end
        local world=self:getPassengerPositionWorldPos(pos)
        if not world then return -1 end
        local dx,dy=float(world.x-x),float(world.y-y)
        return float(float(dx*dx)+float(dy*dy))
    end
    function car:haveOneDoorUnlocked()
        for i=0,self:getPartCount()-1 do
            local p=self:getPartByIndex(i)
            local door=p:getDoor()
            if door and (p:getId():find('Left',1,true) or p:getId():find('Right',1,true))
                and (not door:isLocked() or door:isOpen()) then return true end
        end
        return false
    end
    function car:getAreaFacingPosition(id,out)
        local center=self:getAreaCenter(id,out)
        if center then return self:getFacingPosition(center.x,center.y,self:getZ(),center) end
    end
    function car:distanceToManhatten(x,y)
        return float(abs(float(self:getX()-x))+abs(float(self:getY()-y)))
    end
    function car:isPositionOnLeftOrRight(x,y)
        local script=self:getScript()
        if not script then return false end
        local pos=self:getLocalPos(x,y,0)
        local x0,w=script:getCenterOfMassOffset().x,script:getExtents().x/2
        return pos.x<float(float(x0-w)*float(0.98)) or pos.x>float(float(x0+w)*float(0.98))
    end
    local function attachment(v,id)
        local script=v:getScript()
        if script then return script:getAttachmentById(id) end
    end
    function car:attachmentExist(id) return attachment(self,id)~=nil end
    function car:getAttachmentLocalPos(id,out)
        local a=attachment(self,id)
        if not a then return end
        local v=a:getOffset()
        local m=self:getScript():getModelOffset()
        out=out or Vector3f.new()
        if not m then return out:set(v.x,v.y,v.z) end
        return out:set(v.x+m.x,v.y+m.y,v.z+m.z)
    end
    function car:getAttachmentWorldPos(id,out)
        local v=self:getAttachmentLocalPos(id,out)
        if v then return self:getWorldPos(v,v) end
    end
    local pool={}
    local rect={}
    VehicleRect={}
    function VehicleRect.new() return setmetatable({x=0,y=0,w=0,h=0,z=0},{__index=rect}) end
    function VehicleRect.alloc()
        local r=table.remove(pool) or VehicleRect.new()
        r.free=nil
        return r
    end
    function rect:init(...)
        self.cluster=nil
        if select('#',...)==5 then self.vehicle=nil self.x,self.y,self.w,self.h,self.z=...
        else self.vehicle,self.x,self.y,self.w,self.h,self.z=... end
        return self
    end
    function rect:left() return self.x end
    function rect:top() return self.y end
    function rect:right() return self.x+self.w end
    function rect:bottom() return self.y+self.h end
    function rect:containsPoint(x,y,z,expand)
        local n=expand or 0
        return floor(z)==self.z and x>=self.x-n and y>=self.y-n and x<self:right()+n and y<self:bottom()+n
    end
    function rect:intersects(x,y,right,bottom,n)
        if type(x)=='table' then x,y,right,bottom,n=x:left(),x:top(),x:right(),x:bottom(),0 end
        n=n or 0
        return self.x-n<right and self.y-n<bottom and self:right()+n>x and self:bottom()+n>y
    end
    function rect:isAdjacent(other) return self:intersects(other.x,other.y,other:right(),other:bottom(),1) end
    function rect:release()
        assert(not self.free,'duplicate vehicle rectangle release')
        self.free,self.cluster,self.vehicle=true,nil,nil
        pool[#pool+1]=self
    end
    local poly={}
    VehiclePoly={}
    function VehiclePoly.new()
        local p=setmetatable({z=0,borders={}},{__index=poly})
        for i=1,4 do p['x'..i],p['y'..i]=0,0 p.borders[i-1]=Vector2.new() end
        return p
    end
    local function line(a,b)
        local x,y=float(a.y-b.y),float(b.x-a.x)
        return x,y,float(-x*a.x-y*a.y)
    end
    function VehiclePoly.lineIntersection(a,b,c,d)
        local x,y,k=line(a,b)
        local u,v,w=line(c,d)
        local det=float(x*v-y*u)
        if det~=0 then return vector(nil,float((y*w-k*v)/det),float((k*u-x*w)/det)) end
    end
    function poly:isLeft(x,y,a,b,u,v) return float((a-x)*(v-y)-(u-x)*(b-y)) end
    function poly:containsPoint(x,y)
        local winding=0
        for i=0,3 do
            local a,b=self.borders[i],self.borders[(i+1)%4]
            local s=self:isLeft(a.x,a.y,b.x,b.y,x,y)
            if a.y<=y and b.y>y and s>0 then winding=winding+1
            elseif a.y>y and b.y<=y and s<0 then winding=winding-1 end
        end
        return winding~=0
    end
    function poly:getAABB(out)
        local x,y=floor(min(self.x1,self.x2,self.x3,self.x4)),floor(min(self.y1,self.y2,self.y3,self.y4))
        local r,b=math.ceil(max(self.x1,self.x2,self.x3,self.x4)),math.ceil(max(self.y1,self.y2,self.y3,self.y4))
        return out:init(nil,x,y,r-x,b-y,floor(self.z))
    end
    function poly:isEqual(other)
        for i=1,4 do
            if abs(self['x'..i]-other['x'..i])>=0.001 or abs(self['y'..i]-other['y'..i])>=0.001 then return false end
        end
        return true
    end
    function poly:toByteBuffer(out)
        for i=1,4 do out:putFloat(self['x'..i]) out:putFloat(self['y'..i]) end
        out:putFloat(self.z+32)
    end
    local function corners(out,v,cx,cz,w,h,length,shadow)
        local qx=v.pose and v.pose[1] or 0
        for i=0,3 do
            local left=i==0 or i==3
            local p=v:getWorldPos(cx+(left and -w or w),left==(qx>=0) and h or 0,cz+(i<2 and length or -length))
            out.borders[i]:set(p.x,p.y)
        end
        if not shadow then
            local sum=0
            for i=0,3 do
                local a,b=out.borders[i],out.borders[(i+1)%4]
                sum=math.modf(float(sum+float((b.x-a.x)*(b.y+a.y))))
            end
            if sum<0 then out.borders[1],out.borders[3]=out.borders[3],out.borders[1] end
        end
        for i=1,4 do
            local p=out.borders[i-1]
            out['x'..i],out['y'..i]=p.x,p.y
        end
        out.z=v.z
        return out
    end
    function poly:init(v,radius)
        if radius==nil then
            for i=1,4 do
                self['x'..i],self['y'..i]=v['x'..i],v['y'..i]
                local p=v.borders[i-1]
                self.borders[i-1]:set(p.x,p.y)
            end
            self.z=v.z
            return self
        end
        local spec=v:getScript()
        if not spec then return end
        local e,c=spec:getExtents(),spec:getCenterOfMassOffset()
        return corners(self,v,c.x,c.z,e.x/2+radius,e.y/2+radius,e.z/2+radius,false)
    end
    function car:initShadowPoly()
        local spec=self:getScript()
        if not spec then return self.shadowCoord end
        local e,c=spec:getShadowExtents(),spec:getShadowOffset()
        self.shadowCoord=corners(self.shadowCoord or VehiclePoly.new(),self,c.x,c.y,e.x/2,0,e.y/2,true)
        return self.shadowCoord
    end
    function car:getPoly()
        if not self:getScript() then return self.poly end
        self.poly=(self.poly or VehiclePoly.new()):init(self,0)
        return self.poly
    end
    function car:isInBounds(x,y)
        local p=self:getPoly()
        return p~=nil and p:containsPoint(x,y)
    end
    function car:getClosestWindow(x,y,z,fx,fy)
        if x==nil then return end
        if type(x)=='table' then
            x,y,z,fx,fy=x:getX(),x:getY(),x:getZ(),x:getForwardDirectionX(),x:getForwardDirectionY()
        end
        local script=self:getScript()
        if not script or floor(self.z)~=floor(z) or self:distanceToManhatten(x,y)>5 then return end
        local mid,dz=script:getCenterOfMassOffset().z,script:getExtents().z/2
        for i=0,self:getPartCount()-1 do
            local p=self:getPartByIndex(i)
            local id=p:getArea()
            if p:getWindow() and id and self:isInArea(id,x,y) then
                local a=script:getAreaById(id)
                if a then
                    local side=a.y>mid-dz and a.y<mid+dz
                    local target=self:getWorldPos(side and 0 or a.x,0,side and a.y or 0)
                    local dx,dy=float(target.x-x),float(target.y-y)
                    local len=float(math.sqrt(float(float(dx*dx)+float(dy*dy))))
                    if len>0 and float(float(float(dx/len)*fx)+float(float(dy/len)*fy))>0.5 then return p end
                    break
                end
            end
        end
    end
    local function edge(px,py,x,y,u,v,best,out)
        local ox,oy=out.x,out.y
        local dist=PZMath.closestPointOnLineSegment(x,y,u,v,px,py,0,out)
        if dist<best then return dist end
        out:set(ox,oy)
        return best
    end
    function car:getClosestPointOnExtents(x,y,out)
        local script=self:getScript()
        if not script then out:set(x,y) return 0 end
        local p=self:getLocalPos(x,y,0)
        local c,e=script:getCenterOfMassOffset(),script:getExtents()
        local x0,x1=float(c.x-e.x/2),float(c.x+e.x/2)
        local y0,y1=float(c.z-e.z/2),float(c.z+e.z/2)
        local d=edge(p.x,p.z,x0,y0,x1,y0,math.huge,out)
        d=edge(p.x,p.z,x1,y0,x1,y1,d,out)
        d=edge(p.x,p.z,x0,y1,x1,y1,d,out)
        d=edge(p.x,p.z,x0,y0,x0,y1,d,out)
        self:getWorldPos(out.x,0,out.y,p)
        out:set(p.x,p.y)
        return float(d)
    end
    local function closestPair(v,w,left,right)
        if not v:getScript() then
            left:set(v.x,v.y)
            if w:getScript() then return w:getClosestPointOnPoly(v.x,v.y,right) end
            right:set(w.x,w.y)
            local x,y=float(v.x-w.x),float(v.y-w.y)
            return float(float(x*x)+float(y*y))
        end
        if not w:getScript() then
            right:set(w.x,w.y)
            return v:getClosestPointOnPoly(w.x,w.y,left)
        end
        local a,b=v:getPoly().borders,w:getPoly().borders
        local p,q,best={},{},math.huge
        for i=0,3 do
            local r,s=a[i],a[(i+1)%4]
            for j=0,3 do
                local t,u=b[j],b[(j+1)%4]
                local d=PZMath.closestPointsOnLineSegments(r.x,r.y,s.x,s.y,t.x,t.y,u.x,u.y,p,q)
                if d<best then
                    best=d
                    left:set(p.x,p.y)
                    right:set(q.x,q.y)
                end
            end
        end
        return float(best)
    end
    function car:getClosestPointOnPoly(x,y,out)
        if type(x)=='table' then return closestPair(self,x,y,out) end
        if not self:getScript() then out:set(x,y) return 0 end
        local points=self:getPoly().borders
        local best=math.huge
        for i=0,3 do
            local p,q=points[i],points[(i+1)%4]
            best=edge(x,y,p.x,p.y,q.x,q.y,best,out)
        end
        return float(best)
    end
    function car:getPolyPlusRadius()
        if not self:getScript() then return self.polyPlusRadius end
        local sq=self:getSquare()
        local room=sq and sq:getRoom()
        local def=room and (room.roomDef or room.getRoomDef and room:getRoomDef())
        local inset=def and def.contains and def:contains('garagestorage')
        self.polyPlusRadius=(self.polyPlusRadius or VehiclePoly.new()):init(self,inset and -0.15 or 0.15)
        return self.polyPlusRadius
    end
end
function car:getAnimalTrailerSize()
    local script=self:getScript()
    return script and script:getAnimalTrailerSize() or 0
end
function car:getAnimals()
    local s=state(self)
    local animals=ArrayList.new()
    if s then animals:addAll(s.animals) end
    return animals
end
function car:getAnimalById(id)
    local s=state(self)
    if not s then return end
    for i=0,s.animals:size()-1 do
        local animal=s.animals:get(i)
        if animal:getAnimalID()==id then return animal end
    end
end
function car:getCurrentTotalAnimalSize()
    local s=state(self)
    return s and s.total or 0
end
function car:setCurrentTotalAnimalSize(n)
    local s=state(self)
    if s and type(n)=='number' and n>=0 and n<math.huge then s.total=float(n) end
end
local function recalc(s)
    local total=0
    for i=0,s.animals:size()-1 do total=float(total+s.animals:get(i):getAnimalTrailerSize()) end
    s.total=total
end
function car:canAddAnimalInTrailer(a)
    return state(self)~=nil and api.looseAnimal(a)
        and self:getAnimalTrailerSize()>=float(self:getCurrentTotalAnimalSize()+a:getAnimalTrailerSize())
end
local function standalone(v,a)
    local s=state(v)
    return s and api.looseAnimal(a) and not trailers[a] and not api.inMigration(a)
        and not a:isOnHook() and not (api.boundHook and api.boundHook(a))
        and not a:getHutch() and a:getCell()==s.cell and not a:isDead()
end
local function move(v,a,slot)
    local s=state(v)
    if slot then s.animals:set(slot,a) else s.animals:add(a) end
    trailers[a],a.vehicle=v,v
    a.square,a.current,a.last=nil,nil,nil
    a.position={v:getX(),v:getY(),a:getZ()}
    recalc(s)
end
function car:addAnimalInTrailer(a)
    if not standalone(self,a) or a:getContainer() or a:getItemID()~=0 or a:isHeld()
        or not self:canAddAnimalInTrailer(a) then return end
    if a:getMother() then a.attachMother=a:getMother():getAnimalID() end
    local data=a:getData()
    local actor=data:getAttachedPlayer()
    if api.isPreviewActor(actor) then actor:getAttachedAnimals():remove(a) end
    data:setAttachedPlayer(nil)
    a:removeFromWorld()
    if api.placedAnimal(a) then return end
    move(self,a)
end
function car:addAnimalFromHandsInTrailer(a,actor)
    if not standalone(self,a) or not api.isPreviewPlayer(actor) or api.placedAnimal(a)
        or not self:canAddAnimalInTrailer(a) then return end
    local inv=actor:getInventory()
    if not api.isScratchContainer(inv) or inv:getParent()~=actor then return end
    local item=inv:getAnimalInventoryItem(a)
    if not api.editablePreview(item) or item.animal~=a or item:getContainer()~=inv
        or item:getID()~=a:getItemID() or not api.removePreviewItem(item) then return end
    a:setItemID(0)
    a.container,a.heldBy=nil,nil
    actor:setPrimaryHandItem(nil)
    actor:setSecondaryHandItem(nil)
    move(self,a)
end
function car:replaceGrownAnimalInTrailer(old,grown)
    local s=state(self)
    if not s or trailers[old]~=self or not standalone(self,grown)
        or api.placedAnimal(grown) or grown:getContainer() or grown:getItemID()~=0 then return end
    local slot=s.animals:indexOf(old)
    if slot<0 then return end
    trailers[old],old.vehicle=nil,nil
    move(self,grown,slot)
end
function car:removeAnimalFromTrailer(old)
    local s=state(self)
    if not s or trailers[old]~=self or old:isDead() then return end
    local area=self:getScript():getAreaById('AnimalEntry')
    local sq=self:getSquare()
    if not area or not api.scratchSquare(sq) then return end
    -- A new preview never receives a physics pose. Its saved rotation
    -- is the identity, with the local second horizontal axis mapped to Y.
    local x,y=math.floor(float(self.x+area.x)),math.floor(float(self.y+area.y))
    local exit=s.cell:getGridSquare(x,y,sq:getZ())
    if not api.scratchSquare(exit) then return end
    local a=IsoAnimal.new(s.cell,x,y,sq:getZ(),old:getAnimalType(),old:getBreed())
    if not a then return end
    a:copyFrom(old)
    a.attachTimer=10000
    s.animals:remove(old)
    trailers[old],old.vehicle=nil,nil
    recalc(s)
    return a
end
end
-- Authorization changes in a preview have no route to a host connection.
do
    local function auth()
        return api.enumClass('zombie.vehicles.BaseVehicle$Authorization')
    end
    function car:setNetPlayerAuthorization(mode,id)
        local s=state(self)
        if not s or not mode or not mode.name or auth()[mode:name()]~=mode then return end
        if type(id)~='number' or id%1~=0 or id< -2147483648 or id>2147483647 then return end
        s.auth,s.netId=mode,(id+32768)%65536-32768
        s.authAge,s.authTimeout=10,id==-1 and 0 or 30
    end
    local function modeOf(v)
        local s=state(v)
        return s and s.auth or auth().Server
    end
    function car:isNetPlayerAuthorization(mode) return modeOf(self)==mode end
    function car:isLocalPhysicSim() return self:isNetPlayerAuthorization(auth().Server) end
    function car:getNetPlayerId() local s=state(self); return s and s.netId or -1 end
    function car:isNetPlayerId(id) return id==self:getNetPlayerId() end
    function car:getAuthorizationDescription()
        return string.format('vid:%s(%d) pid:(%d) auth=%s static=%s active=%s',
            self:getScriptName(),self:getId(),self:getNetPlayerId(),modeOf(self):name(),
            tostring(self.isStatic~=false),tostring(self.isActive==true))
    end
    function car:getPVPPlayerDriver()
        local p=roster[self:getNetPlayerId()] or self:getDriverRegardlessOfTow()
        if p and (api.isObservedPlayer(p) or api.isPreviewPlayer(p)) then return p end
    end
    function car:updateLastKnwnDriver()
        local current=self:getDriverRegardlessOfTow()
        if current then self.lastDrivenBy=current end
    end
    function car:getCurrentOrLastKnownDriver()
        return self:getDriverRegardlessOfTow() or self.lastDrivenBy
    end
end
do
    local function same(v,actor)
        local s=state(v)
        return s and api.scratchCell(s.cell) and api.soundPreviewVehicle(v,s.cell)
            and api.isPreviewActor(actor) and actor:getCell()==s.cell
    end
    local function recalc(actor)
        if api.isPreviewPlayer(actor) and actor:isLocalPlayer() then actor.dirtyRecalcGridStackTime=10 end
    end
    function car:setPassenger(index,actor,offset)
        if not same(self,actor) or not offset then return false end
        local seat=self:getPassenger(index)
        if not seat or seat.character and seat.character~=actor then return false end
        local other=self:getSeat(actor)
        if other~=-1 and other~=index then return false end
        local point=Vector3f.new():set(offset.x,offset.y,offset.z)
        if index==0 then self:setNeedPartsUpdate(true) end
        seat.character,seat.offset=actor,point
        self:updateLastKnwnDriver()
        return true
    end
    function car:clearPassenger(index)
        if not state(self) then return false end
        local seat=self:getPassenger(index)
        if not seat then return false end
        if index==0 then self:updateLastKnwnDriver() end
        seat.character=nil
        seat.offset=(seat.offset or Vector3f.new()):set(0,0,0)
        return true
    end
    function car:setCharacterPosition(actor,index,id)
        if not same(self,actor) then return end
        local p=self:getPassengerPosition(index,id)
        if not p then return end
        if self:getCharacter(index)==actor then
            local seat=self:getPassenger(index)
            seat.offset=(seat.offset or Vector3f.new()):set(p.offset.x,p.offset.y,p.offset.z)
        else
            local loc
            if p.area then
                local area=self:getScript():getAreaById(p.area)
                if not area then return end
                loc=self:areaPositionWorld4PlayerInteract(area,Vector2.new())
            else loc=self:getPassengerPositionWorldPos(p,Vector3f.new()) end
            if not loc then return end
            actor:setX(loc.x)
            actor:setY(loc.y)
            actor:setZ(p.area and math.floor(self:getZ()) or loc.z)
        end
        recalc(actor)
    end
    function car:switchSeat(actor,index)
        if not same(self,actor) then return end
        local from=self:getSeat(actor)
        if from==-1 or not self:getPassenger(index) or from~=index and self:getCharacter(index) then return end
        local inside=self:getPassengerPosition(index,'inside')
        self:clearPassenger(from)
        self:setPassenger(index,actor,inside and inside.offset or Vector3f.new())
    end
    function car:updateHasExtendOffset(actor)
        if state(self) then self.hasExtendOffset,self.hasExtendOffsetExiting=false,false end
    end
    local function exitOffset(v,actor,leaving)
        if not state(v) then return end
        v.hasExtendOffsetExiting=leaving
        v:updateHasExtendOffset(actor)
        v:getPoly()
    end
    function car:updateHasExtendOffsetForExit(actor) exitOffset(self,actor,true) end
    function car:updateHasExtendOffsetForExitEnd(actor) exitOffset(self,actor,false) end
    function car:enter(index,actor,offset)
        if not same(self,actor) or not self:getPassenger(index) then return false end
        local current=self:getCharacter(index)
        if current and current~=actor then return false end
        if not offset then
            local part=self:getPartForSeatContainer(index)
            if not part or not part:getInventoryItem() then return false end
            local outside=self:getPassengerPosition(index,'outside')
            if not outside then return false end
            offset=outside.offset
        end
        local previous=actor:getVehicle()
        if previous and not previous:exit(actor) then return false end
        if not self:setPassenger(index,actor,offset) then return false end
        actor:setVehicle(self)
        actor:setCollidable(false)
        recalc(actor)
        return true
    end
    function car:enterRSync(index,actor,vehicle)
        if not same(self,actor) or vehicle~=self then return false end
        local p=self:getPassengerPosition(index,'inside')
        if not p or not self:setPassenger(index,actor,p.offset) then return false end
        actor:setVehicle(vehicle)
        actor:setCollidable(false)
        return true
    end
    function car:exit(actor)
        if not same(self,actor) or not self:clearPassenger(self:getSeat(actor)) then return false end
        actor:setVehicle(nil)
        actor.savedVehicleSeat=-1
        actor:setCollidable(true)
        if not self:getDriver() and self:isHornSounding() then self:onHornStop() end
        self.polyGarageCheck,self.polyDirty=true,true
        return true
    end
    function car:exitRSync(actor)
        if not same(self,actor) then return false end
        local index=self:getSeat(actor)
        if not self:clearPassenger(index) then return false end
        actor:setVehicle(nil)
        actor:setCollidable(true)
        self:setCharacterPosition(actor,index,'outside')
        return true
    end
    function car:hasRoof(index)
        local p=self:getScriptPassenger(index)
        return p~=nil and p.hasRoof==true
    end
    function car:onHornStart()
        local s=state(self)
        if not s or not api.soundPreviewVehicle(self,s.cell) then return end
        self.horn=true
        changed(self,1024)
        if self:hasHorn() then
            WorldSoundManager.instance:addSound(self,self:getXi(),self:getYi(),self:getZi(),150,150,false,0,1,false,true,false,false,true)
        end
    end
    function car:onHornStop()
        if not state(self) then return end
        self.horn=false
        changed(self,1024)
    end
end
function car:getObjectName() return 'Vehicle' end
function car:getMinimumSimulationLevel() return UpdateSchedulerSimulationLevel.FULL end
function car:isDoColor() return self.doColor~=false end
function car:setDoColor(enabled) if state(self) then self.doColor=enabled==true end end
function car:isSmashed() return self:getScriptName():find('Smashed',1,true)~=nil end
function car:isBurnt() return self:getScriptName():find('Burnt',1,true)~=nil end
function car:isBurntOrSmashed() return self:isBurnt() or self:isSmashed() end
function car:isOperational()
    for _,p in ipairs(self.parts) do
        local name=p:getLuaFunction('checkOperate')
        if name and self:callLuaBoolean(name,self,p)~=true then return false end
    end
    return true
end
function car:isDriveable() return self:isEngineWorking() and self:isOperational() end
function car:isAnyDoorLocked()
    for i=0,self:getMaxPassengers()-1 do
        local p=self:getPassengerDoor(i)
        local d=p and p:getDoor()
        if d and d:isLocked() then return true end
    end
    return false
end
function car:getSwitchSeatSound(from,to)
    local row=self:getSwitchSeat(from,to)
    if row then return row.sound end
end
function car:isPassengerUseDoor2(actor,seat)
    local alt=self:getPassengerPosition(seat,'outside2')
    local point=alt and self:getPassengerPositionWorldPos(alt)
    if not point then return false end
    local dx,dy,dz=float(point.x-actor:getX()),float(point.y-actor:getY()),float(point.z-actor:getZ())
    return float(float(dx*dx)+float(dy*dy)+float(dz*dz))<4
end
do
    -- The dedicated build exposes no automatic seat preference.
    -- Explicit passenger positions and area interactions remain usable.
    function car:getBestSeat(actor) return -1 end
    function car:intersectLineWithPoly(x,y,u,v,out)
        if not self:getScript() then return false end
        local points=self:getPoly().borders
        local closest,px,py=math.huge
        for i=0,3 do
            local a,b=points[i],points[(i+1)%4]
            if PZMath.intersectLineSegments(x,y,u,v,a.x,a.y,b.x,b.y,out) then
                local dist=IsoUtils.DistanceToSquared(x,y,out.x,out.y)
                if dist<closest then closest,px,py=dist,out.x,out.y end
            end
        end
        if not px then return false end
        local world=self:getWorldPos(px,0,py,Vector3f.new())
        out:set(world.x,world.y)
        return true
    end
    local function exitBlocked(v,actor,index,second)
        local s=state(v)
        if not s or not api.soundPreviewVehicle(v,s.cell)
            or actor and (not api.isPreviewActor(actor) or actor:getCell()~=s.cell) then return true end
        local inside=v:getPassengerPosition(index,'inside')
        local outside=v:getPassengerPosition(index,second and 'outside2' or 'outside')
        if not inside or not outside then return true end
        local dest=v:getPassengerPositionWorldPos(outside,Vector3f.new())
        local seat=v:getPassengerPositionWorldPos(inside,Vector3f.new())
        if not dest or not seat then return true end
        if not second and outside.area then
            local part=v:getScript():getAreaById(outside.area)
            local pos=v:areaPositionWorld4PlayerInteract(part,Vector2.new())
            if not pos then return true end
            dest.x,dest.y=pos.x,pos.y
        end
        local map=api.pathMapFor(s.cell)
        if not map or map:lineClearCollide(seat.x,seat.y,dest.x,dest.y,v:getZi(),v,false,false) then return true end
        if second then
            local passenger=v:getCharacter(index)
            if api.isPreviewPlayer(passenger) then
                local square=s.cell:getGridSquare(math.floor(dest.x),math.floor(dest.y),0)
                if not api.scratchSquare(square) or not SafeHouse.isPlayerAllowedOnSquare(passenger,square) then return true end
            end
        end
        return false
    end
    function car:isExitBlocked(actor,seat)
        if seat==nil then seat,actor=actor,nil end
        return exitBlocked(self,actor,seat,false)
    end
    function car:isEnterBlocked(actor,seat) return self:isExitBlocked(actor,seat) end
    function car:isExitBlocked2(seat) return exitBlocked(self,nil,seat,true) end
    function car:isEnterBlocked2(actor,seat) return self:isExitBlocked2(seat) end
end
function BaseVehicle.getFakeSpeedModifier()
    local limit=getServerOptions():getDouble('SpeedLimit')
    if limit then return float(120/math.min(120,float(limit))) end
end
function car:getCurrentSpeedForRegulator()
    return math.max(5,5*math.floor(float(self:getCurrentSpeedKmHour()/5)))
end
function car:getThrottle() return self.throttle or 0 end
function car:setClientForce(n)
    if state(self) and self.physics then self.physics.clientForce=float(n) end
end
function car:getClientForce() if self.physics then return self.physics.clientForce end end
function car:getForce()
    if self.physics then return float(self.physics.engineForce-self.physics.brakingForce) end
end
function car:getRemainingFuelPercentage()
    local tank=self:getGasTank()
    if not tank then return 0 end
    local amount,capacity=tank:getContainerContentAmount(),tank:getContainerCapacity()
    if amount and capacity then return float(float(amount/capacity)*100) end
end
function car:getTotalContainerItemWeight()
    local total=0
    for _,p in ipairs(self.parts) do
        local bag=p:getItemContainer()
        if p.hasCargo and not bag then return end
        if bag then total=float(total+bag:getCapacityWeight()) end
    end
    return total
end
function car:getVehicleEngineRPM()
    local script=self:getScript()
    if not script then return end
    local kind=script:getEngineRPMType()
    if self.rpmType~=kind or not self.rpmSchedule then
        self.rpmType=kind
        self.rpmSchedule=getScriptManager():getVehicleEngineRPM(kind) or VehicleEngineRPM.new()
    end
    return self.rpmSchedule
end
do
    local function fuelArea(self)
        local script=self:getScript()
        return script and script:getAreaById('GasTank')
    end
    function car:leftSideFuel() local a=fuelArea(self); return a~=nil and a.x>=0 end
    function car:rightSideFuel() local a=fuelArea(self); return a~=nil and a.x<=0 end
    function car:isGasTakeSide(side)
        return side:find('Left',1,true)~=nil and self:leftSideFuel()
            or side:find('Right',1,true)~=nil and self:rightSideFuel()
    end
end
function car:isPointLeftOfCenter(x,y)
    local f=self:getForwardVector(Vector3f.new())
    local dx,dy=float(x-self.x),float(y-self.y)
    return float(f.x*dy)-float(f.z*dx)<0
end
function car:getSquareForArea(name)
    local center=self:getAreaCenter(name)
    if not center then return self:getSquare() end
    local s=state(self)
    local cell=s and s.cell or api.cell
    return cell:getGridSquare(math.floor(center.x),math.floor(center.y),math.floor(self.z))
end
function car:isDoingOffroad()
    local sq=self:getSquare()
    local surface=sq and sq.getFloor and sq:getFloor()
    local sprite=surface and surface:getSprite()
    local name=sprite and sprite:getName()
    return name~=nil and not name:find('carpentry_02',1,true)
        and not name:find('blends_street',1,true) and not name:find('floors_exterior_street',1,true)
end
function car:isInForest()
    local sq=self:getSquare()
    local zone=sq and sq.getZone and sq:getZone()
    local name=zone and zone:getType()
    return name=='Forest' or name=='DeepForest' or name=='FarmLand'
end
function car:getOffroadEfficiency()
    local script=self:getScript()
    if script then return float(script:getOffroadEfficiency()*(self:isInForest() and 1.5 or 2)) end
end
function car:getTowingPartner() return self:getVehicleTowing() or self:getVehicleTowedBy() end
function car:getTowingLocalPos(name,out) return self:getAttachmentLocalPos(name,out) end
function car:getTowedByLocalPos(name,out) return self:getAttachmentLocalPos(name,out) end
function car:getTowingWorldPos(name,out)
    local p=self:getTowingLocalPos(name,out)
    if p then return self:getWorldPos(p,p) end
end
function car:getTowedByWorldPos(name,out)
    local p=self:getTowedByLocalPos(name,out)
    if p then return self:getWorldPos(p,p) end
end
function car:isBeingTowedBackwards()
    if not self:getVehicleTowedBy() then return false end
    local name=self:getTowAttachmentSelf()
    local p=name and self:getTowedByLocalPos(name)
    return p~=nil and p.z<0
end
function car:getPlayerTrailerLocalPos(name,left,out)
    local script=self:getScript()
    local point=script and script:getAttachmentById(name)
    if not point then return end
    local center,e=script:getCenterOfMassOffset(),script:getExtents()
    local x=float(center.x+e.x/2+.35)
    local z=float(center.z+(point:getOffset().z>0 and 1 or -1)*(e.z/2+.35))
    return (out or Vector3f.new()):set(left and x or -x,0,z)
end
function car:getFudgedMass()
    local tow=self:getVehicleTowedBy()
    local trailer=self:getScriptName():find('Trailer',1,true)
    if tow and trailer and tow:isAttachingTrailer() then
        local mass=self:getMass()
        if mass then return float(mass*float(.2)) end
        return
    end
    if tow and not trailer and self:isBurnt() and tow:getDriver() and tow:isEngineRunning() then
        local mass,script=tow:getMass(),self:getScript()
        if not mass or not script then return end
        local adjusted=math.max(250,float(mass/float(3.7)))
        if script:getWheelCount()==0 then return math.min(adjusted,200) end
        return adjusted
    end
    return self:getMass()
end
do
    -- Generated by tools/vehicle_part_weights.py
    local additional={
        Front={
            {'HeadlightRight',20},{'HeadlightLeft',20},{'TireFrontRight',19},{'TireFrontLeft',19},
            {'Engine',5},{'EngineDoor',10},{'Battery',5},{'Windshield',20},
            {'Heater',2},{'Hood',10},{'Radio',0.5},{'GloveBox',0.5},
            {'lightbar',20},
        },
        Rear={
            {'HeadlightRearRight',19},{'HeadlightRearLeft',19},{'TireRearRight',19},{'TireRearLeft',19},
            {'WindshieldRear',19},{'TruckBed',5},{'TrunkDoor',10},{'DoorRear',9},
            {'Muffler',0.5},{'lightbar',20},
        },
        Right={
            {'WindowRearRight',19},{'WindowFrontRight',19},{'TireRearRight',19},{'TireFrontRight',19},
            {'HeadlightRight',19},{'DoorFrontRight',19},{'DoorRearRight',19},{'HeadlightRearRight',19},
            {'GasTank',9},{'lightbar',20},
        },
        Left={
            {'WindowRearLeft',19},{'WindowFrontLeft',19},{'TireRearLeft',19},{'TireFrontLeft',19},
            {'HeadlightLeft',19},{'DoorFrontLeft',19},{'DoorRearLeft',19},{'HeadlightRearLeft',19},
            {'GasTank',9},{'lightbar',20},
        },
    }
    function car:buildVehiclePartList(id,weight,out)
        local part=self:getPartById(id)
        if part and part:getCondition()~=0 then
            out[#out+1]={vehiclePart=part,weight=weight}
        end
    end
    function car:getWeightedRandomPart(list)
        local total=0
        for _,candidate in ipairs(list) do total=float(total+candidate.weight) end
        if #list==0 then return end
        local target=float(ZombRandFloat(0,1)*total)
        for _,candidate in ipairs(list) do
            target=float(target-candidate.weight)
            if target<=0 then return candidate.vehiclePart end
        end
    end
    local function pick(self,side,gas)
        local out={}
        for _,part in ipairs(self.parts) do
            local id=part:getId()
            if gas or id:find(side,1,true) then self:buildVehiclePartList(id,1,out) end
        end
        for _,rule in ipairs(additional[side]) do self:buildVehiclePartList(rule[1],rule[2],out) end
        return self:getWeightedRandomPart(out)
    end
    function car:getWeightedRandomSidePart(side) return pick(self,side,self:isGasTakeSide(side)) end
    function car:getWeightedRandomFrontPart() return pick(self,'Front',false) end
    function car:getWeightedRandomRearPart() return pick(self,'Rear',false) end
    local function bounds(self)
        local script=self:getScript()
        if not script then return end
        local e,c=script:getExtents(),script:getCenterOfMassOffset()
        return float(c.x-e.x*.5),float(c.x+e.x*.5),float(c.z-e.z*.5),float(c.z+e.z*.5)
    end
    function car:getPartByDirection(x,y,z)
        local a,b,c,d=bounds(self)
        if not a then return end
        local localPos=self:getLocalPos(x,y,z)
        local k=float(.98)
        if localPos.x<float(a*k) then return self:getWeightedRandomSidePart('Right') end
        if localPos.x>float(b*k) then return self:getWeightedRandomSidePart('Left') end
        if localPos.z<float(c*k) then return self:getWeightedRandomRearPart() end
        if localPos.z>float(d*k) then return self:getWeightedRandomFrontPart() end
        return self:getAnyRandomPart()
    end
    function car:isCharacterAdjacentTo(actor)
        if self:getZi()~=math.floor(actor:getZ()) then return false end
        local a,b,c,d=bounds(self)
        if not a then return false end
        local p=self:getLocalPos(actor:getX(),actor:getY(),0)
        return p.x>=a-.5 and p.x<b+.5 and p.z>=c-.5 and p.z<d+.5
    end
    function car:isCharacterInFront(actor)
        return self:getLocalPos(actor:getX(),actor:getY(),actor:getZ()).z>0
    end
    function car:getNearestBodyworkPart(actor)
        for _,part in ipairs(self.parts) do
            local c=part:getCategory()
            if (c=='door' or c=='bodywork') and self:isInArea(part:getArea(),actor)
                and part:getCondition()>0 then return part end
        end
    end
    function car:getNearestVehiclePart(x,y,z,allowDestroyed)
        local script=self:getScript()
        if not script then return end
        local xyz=BaseVehicle.allocVector3f():set(x,y,z)
        local q=BaseVehicle.allocVector3f()
        local best,distance=nil,math.huge
        for i=0,script:getAreaCount()-1 do
            local a=script:getArea(i)
            local p=self:getPartById(a.id)
            if p and (allowDestroyed or p:getCondition()~=0) and self:isInArea(a.id,xyz) then
                self:getWorldPos(a.x,a.y,z,q)
                local d=float(math.sqrt((x-q.x)^2+(y-q.y)^2+(z-q.z)^2))
                if d<distance then best,distance=p,d end
            end
        end
        BaseVehicle.releaseVector3f(q)
        BaseVehicle.releaseVector3f(xyz)
        return best
    end
    local function visible(self,x,y,u,v,last)
        local s=state(self)
        local map=api.pathMapFor(s and s.cell or api.cell)
        if not map or not map.lineClearCollide then return false end
        return map:lineClearCollide(x,y,u,v,self:getZi(),self,false,last)==false
    end
    function car:getUseablePart(actor,checkDir)
        local x,y=actor:getX(),actor:getY()
        if actor:getVehicle() or math.floor(actor:getZ())~=self:getZi() or
            (x-self.x)^2+(y-self.y)^2>36 then return end
        local script=self:getScript()
        local _,_,lo,hi=bounds(self)
        if not lo then return end
        for _,part in ipairs(self.parts) do
            local id=part:getArea()
            local use=id and part:getLuaFunction('use')
            if use and use~='' and self:isInArea(id,actor) then
                local center=self:areaPositionLocal(script:getAreaById(id))
                if center then
                    if checkDir==false then return part end
                    local side=center.y>lo and center.y<hi
                    local p=self:getWorldPos(side and 0 or center.x,0,side and center.y or 0)
                    local dx,dy=p.x-x,p.y-y
                    local dot=dx*actor:getForwardDirectionX()+dy*actor:getForwardDirectionY()
                    if dot>.5*math.sqrt(dx*dx+dy*dy) and visible(self,x,y,p.x,p.y,true) then return part end
                    return
                end
            end
        end
    end
    function car:getPlayerTrailerWorldPos(name,left,out)
        local localPos=self:getPlayerTrailerLocalPos(name,left,out)
        if not localPos then return end
        local pos=self:getWorldPos(localPos,localPos)
        pos.z=self:getZi()
        local tow=self:getTowingWorldPos(name)
        if tow and visible(self,pos.x,pos.y,tow.x,tow.y,false) then return pos end
    end
    local function intersection(a,b,extent,out)
        local lo,hi=0,1
        local dir={}
        for _,axis in ipairs({'x','y','z'}) do
            local origin,pad=a[axis],extent[axis]
            local delta=float(b[axis]-origin)
            dir[axis]=delta
            if math.abs(delta)<1e-6 then
                if origin< -pad or origin>pad then return end
            else
                local u,v=float(float(-pad-origin)/delta),float(float(pad-origin)/delta)
                if u>v then u,v=v,u end
                lo,hi=math.max(u,lo),math.min(v,hi)
                if lo>hi then return end
            end
        end
        return out:set(a.x+float(dir.x*lo),a.y+float(dir.y*lo),a.z+float(dir.z*lo))
    end
    function car:getIntersectPoint(a,b,half,out)
        if out then return intersection(a,b,half,out) end
        local s=self:getScript()
        if not s then return end
        local e,c=s:getExtents(),s:getCenterOfMassOffset()
        local limit=BaseVehicle.allocVector3f():set(e.x*.5+c.x,e.y*.5+c.y,e.z*.5+c.z)
        local p=self:getLocalPos(a,BaseVehicle.allocVector3f())
        local q=self:getLocalPos(b,BaseVehicle.allocVector3f())
        local hit=intersection(p,q,limit,half or Vector3f.new())
        BaseVehicle.releaseVector3f(p)
        BaseVehicle.releaseVector3f(q)
        BaseVehicle.releaseVector3f(limit)
        if hit then return self:getWorldPos(hit,hit) end
    end
end
function api.refreshCabins(rows)
    byId,passengers={},{}
    visible:clear()
    for _,actor in pairs(roster) do actor.getVehicle,actor.isDriving=getVehicle,isDriving end
    for _,row in ipairs(rows) do
        local v=setmetatable(row,car)
        api.tagScriptView(v,'BaseVehicle')
        v.speed=0
        loadSignals(v)
        byId[v.id]=v
        visible:add(v)
        local collection=setmetatable(v.parts,parts)
        collection.owner,collection.byName=v,{}
        v.lights={}
        local script=v:getScript()
        if script then v.maxSpeed,v.initialMass=script.maxSpeed,script:getMass() end
        for index,p in ipairs(collection) do
            setmetatable(p,part)
            partReceivers[p]=true
            api.tagScriptView(p,'VehiclePart')
            p.index,p.owner=index-1,v
            p[2]=math.min(100,math.max(0,p[2]))
            local spec=p:getScriptPart()
            p.flags,p.specific=0,true
            if spec then p.category,p.specific=spec.category,spec.specificItem end
            if p.lamp then
                p:createSpotLight(p.lamp[1],p.lamp[2],p.lamp[4],p.lamp[3],.96,p.focus)
                p.light.active,p.lamp=p.active,nil
                v.lights[#v.lights+1]=p
            end
            if p[1] then collection.byName[p[1]]=p end
            if p[4]~=nil then p.door=api.tagScriptView(setmetatable({part=p},door),'VehicleDoor') end
            if p[7]~=nil then
                p.window=api.tagScriptView(setmetatable({part=p,delta=p[7] and 1 or 0},window),'VehicleWindow')
            end
        end
        if v:getEngine() then v:getVehicleEngine() end
        for _,p in ipairs(collection) do
            local spec=p:getScriptPart()
            local parent=spec and spec.parent and collection.byName[spec.parent]
            if parent and parent~=p then parent:addChild(p) p.parent=parent end
        end
        for _,s in ipairs(v.seats) do
            if s.door and s.window then
                local d,w=v:getPartByIndex(s.door),v:getPartByIndex(s.window)
                if d and w and d:getDoor() and w:getWindow() and not w.parent then
                    d:addChild(w)
                    w.parent=d
                end
            end
            if s.online then
                s.character=roster[s.online]
                if s.character then passengers[s.character]=v end
            end
        end
        v:updateLastKnwnDriver()
    end
end
"#;
