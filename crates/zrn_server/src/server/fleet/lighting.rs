use super::*;

#[derive(Clone, Copy)]
enum Setting {
    Headlights(bool),
    Flash(u8),
    Siren(u8),
    Horn(bool),
    Reverse(bool),
}

// One named primitive in the stock command table. No vehicle identifier
// comes from the caller. Occupancy binds the command to a particular car.
fn request(mut b: &[u8]) -> Option<Setting> {
    let method=stock::text(&mut b, 48)?;
    b=b.strip_prefix(&[1,0,0,0,1,0])?;
    let key=stock::text(&mut b, 8)?;
    if method==b"onHorn" || method==b"onBackSignal" {
        if key!=b"state" {return None}
        b=b.strip_prefix(&[0])?;
        let state=match stock::text(&mut b,5)? {
            b"start"=>true,
            b"stop"=>false,
            _=>return None,
        };
        if !b.is_empty() {return None}
        return Some(if method==b"onHorn" {Setting::Horn(state)} else {Setting::Reverse(state)})
    }
    if method==b"setHeadlightsOn" {
        let [3, value @ 0..=1]=b else {return None};
        return (key==b"on").then_some(Setting::Headlights(*value==1));
    }
    let raw=b.strip_prefix(&[1])?;
    let mode=f64::from_be_bytes(raw.try_into().ok()?);
    if key!=b"mode" || !(0.0..=3.0).contains(&mode) || mode.fract()!=0.0 {return None}
    match method {
        b"setLightbarLightsMode"=>Some(Setting::Flash(mode as u8)),
        b"setLightbarSirenMode"=>Some(Setting::Siren(mode as u8)),
        _=>None,
    }
}

fn key(id:i16, field:i32)->Control { Control(125,i32::from(id),field) }

pub(super) fn binding(body:&[u8])->[i64;2] {
    let hash=ring::digest::digest(&ring::digest::SHA256,body);
    let half=|i:usize| i64::from_be_bytes(hash.as_ref()[i..i+8].try_into().unwrap());
    [half(0),half(8)]
}

impl Car {
    fn lamp_power(&self,w:&WorldHost<'_>)->bool {
        if let Some(charge)=&self.battery_overlay {return charge.uses>0}
        let Some(dir)=&self.directory else {return false};
        dir.parts.iter().find(|p| &self.body[p.name.0..p.name.1]==b"Battery")
            .and_then(|p|p.item)
            .is_some_and(|(a,b)| w.pack.items.parked_charge(&self.body[a..b]).is_some_and(|v|v>0.))
    }

    fn lighting_value(&self,setting:Setting,seconds:u64)->Option<(i32,i64)> {
        let dir=self.directory.as_ref()?;
        match setting {
            Setting::Headlights(on)=>Some((0,i64::from(on))),
            Setting::Horn(on)=>Some((6,i64::from(on))),
            Setting::Reverse(on)=>Some((7,i64::from(on))),
            Setting::Flash(mode) | Setting::Siren(mode)=>{
                let lightbar=dir.parts.iter().find(|p| &self.body[p.name.0..p.name.1]==b"lightbar")?;
                let selected=if lightbar.condition<=0 {0} else {mode};
                if matches!(setting,Setting::Flash(_)) {
                    Some((1,i64::from(selected)))
                } else {
                    let time=i64::try_from(seconds).ok()?.checked_mul(4)?;
                    Some((2,time.checked_add(i64::from(selected))?))
                }
            }
        }
    }

    fn apply_lighting(&mut self,field:i32,value:i64,powered:bool) {
        let dir=self.directory.as_ref().expect("catalog lighting directory");
        let h=dir.header;
        match field {
            0=>{
                self.body[h+29]=value as u8;
                for p in &dir.parts {
                    if let Some(at)=p.light
                        && self.body[p.name.0..p.name.1].starts_with(b"Headlight")
                    {
                        self.body[at]=u8::from(value!=0 && powered && p.installed && p.item.is_some());
                    }
                }
            }
            1=>self.body[h+33]=value as u8,
            2=>{
                self.body[h+34]=(value&3) as u8;
                let hour=(value/4) as f64/3600.;
                self.body[dir.siren..dir.siren+8].copy_from_slice(&hour.to_be_bytes());
            }
            _=>unreachable!(),
        }
    }

    pub(super) fn clear_driver_sounds(&mut self) {
        if !self.signals_touched {return}
        if let Some(dir)=&self.directory {
            let h=dir.header;
            if self.body[h+31]!=0 || self.body[h+32]!=0 {
                self.body[h+31..=h+32].fill(0);
                self.signal_correction=true;
            }
        }
        self.signals_touched=false;
    }
    fn lighting_update(&self,field:i32)->Vec<u8> {
        let dir=self.directory.as_ref().expect("bound lighting directory");
        let h=dir.header;
        let mut frame=self.prefix(70);
        if field==0 {
            let lamps:Vec<u8>=dir.parts.iter().filter_map(|p|p.light.map(|at|self.body[at])).collect();
            frame.extend(8u16.to_be_bytes());
            frame.extend((3+lamps.len() as u16).to_be_bytes());
            frame.extend([self.body[h+29],0,lamps.len() as u8]);
            frame.extend(lamps);
        } else {
            // Only passive parked saves enter this branch. Active alarm
            // timing needs its own event stream and is left intact.
            let flags=(self.body[h+31]<<2)|(self.body[h+32]<<3);
            frame.extend(1024u16.to_be_bytes());
            frame.extend(3u16.to_be_bytes());
            frame.extend([flags,self.body[h+33],self.body[h+34]]);
        }
        frame.push(255);
        frame
    }
}

impl Fleet {
    pub(in crate::server) fn restore_lighting(&mut self,w:&WorldHost<'_>)->io::Result<()> {
        let bad=||io::Error::other("inconsistent parked lighting checkpoint");
        for (Control(tag,id,slot),value) in w.controls.entries() {
            if tag!=125 {continue}
            let id=i16::try_from(id).map_err(|_|bad())?;
            let car=self.0.get_mut(&id).ok_or_else(bad)?;
            let dir=car.directory.as_ref().ok_or_else(bad)?;
            let get=|field| w.controls.get(key(id,field));
            if get(3)!=Some(car.lighting_binding[0]) || get(4)!=Some(car.lighting_binding[1])
                || !(0..=2).any(|k| get(k).is_some()) || car.seats.is_empty()
            {return Err(bad())}
            if slot==5 {
                let uses=i32::try_from(value).map_err(|_|bad())?;
                let image=car.battery_image(w,Some(uses),0,0).ok_or_else(bad)?;
                if uses==0 {
                    let on=car.body[dir.header+29];
                    car.apply_lighting(0,i64::from(on),false);
                }
                car.battery_overlay=Some(image);
                continue
            }
            if slot>=3 {continue}
            if slot==0 {
                if !(0..=1).contains(&value) || (i64::from(car.body[dir.header+29])
                    ^ (w.controls.revision(key(id,0)) & 1))!=value {return Err(bad())}
            } else {
                let mode=if slot==1 {Setting::Flash(value as u8)} else {Setting::Siren((value&3) as u8)};
                if value<0 || slot==1 && value>3 || car.lighting_value(mode,(value/4) as u64)!=Some((slot,value)) {
                    return Err(bad())
                }
            }
            let power=car.lamp_power(w);
            car.apply_lighting(slot,value,power);
        }
        Ok(())
    }
}

impl Host<'_> {
    pub(in crate::server) fn lighting_command(&mut self,i:usize,frame:&[u8],ms:u64)->io::Result<bool> {
        let [134,0,198,0 | 255,rest @ ..]=frame else {return Ok(false)};
        let mut b=rest;
        if stock::text(&mut b,48)!=Some(&b"vehicle"[..]) {return Ok(false)}
        let Some(setting)=request(b) else {return Ok(false)};
        let p=&self.live[i];
        let Some((actor,pos,width))=self.world.viewer(p) else {return Ok(true)};
        let Some((id,seat))=self.fleet.occupied(p.link) else {return Ok(true)};
        let Some(car)=self.fleet.0.get(&id) else {return Ok(true)};
        let Some(dir)=&car.directory else {return Ok(true)};
        // Never leave an active signal latched because the driver's
        // stop arrived behind a full outbound queue or an action.
        if seat==0 && car.signals_touched
            && matches!(setting,Setting::Horn(false)|Setting::Reverse(false))
            && car.seats[0].passenger.as_ref().is_some_and(|s|s.online==actor.online())
        {
            let at=dir.header+if matches!(setting,Setting::Horn(false)) {31} else {32};
            if car.body[at]!=0 {
                let car=self.fleet.0.get_mut(&id).unwrap();
                car.body[at]=0;
                car.signal_correction=true;
                if self.script_packet(i,frame,ms).is_none() {
                    self.live[i].script_until=self.live[i].script_until.max(ms).saturating_add(100);
                }
            }
            return Ok(true)
        }
        if p.overflow || p.script_until>ms.saturating_add(1000) || self.world.inventory.is_some()
            || !p.parked_ready(id) || !pos.relevant(car.at,width) || !p.downloads.ground_visible(car.chunk())
            || self.trade.active_for(p.link) || self.survival.sleeping(actor.owner)
            || !self.survival.summary(actor.owner).is_some_and(|(_,hp)|hp>0.)
            || !car.seats[seat].passenger.as_ref().is_some_and(|s|s.online==actor.online() && s.position==b"inside")
        {return Ok(true)}
        let Some((slot,value))=car.lighting_value(setting,self.world.clock.age_seconds()) else {return Ok(true)};
        let momentary=matches!(setting,Setting::Horn(_)|Setting::Reverse(_));
        if momentary && seat!=0 {return Ok(true)}
        if slot!=0 {
            let start=f64::from_be_bytes(car.body[dir.paint+27..dir.paint+35].try_into().unwrap());
            if !start.is_finite() || start>0. || car.body[dir.header+33..=dir.header+34].iter().any(|&m|m>3) {
                return Ok(true)
            }
        }
        let unchanged=match slot {
            0=>car.body[dir.header+29]==value as u8,
            1=>car.body[dir.header+33]==value as u8,
            6=>car.body[dir.header+31]==value as u8,
            7=>car.body[dir.header+32]==value as u8,
            _=>self.world.controls.get(key(id,2))==Some(value),
        };
        if unchanged {return Ok(true)}
        let mut recipients=Vec::new();
        for (index,peer) in self.live.iter().enumerate() {
            if peer.cars.contains(&id) && !peer.retiring_cars.contains(&id)
                && self.world.viewer(peer).is_some_and(|(_,at,w)| at.relevant(car.at,w))
                && peer.downloads.ground_visible(car.chunk())
            {
                if peer.overflow || peer.out.len()>=64 {return Ok(true)}
                recipients.push(index);
            }
        }
        let update=if momentary {
            // A held signal belongs to the driver's connection. Do not
            // journal the pressed state as a permanent vehicle edit.
            let offset=dir.header+if slot==6 {31} else {32};
            let car=self.fleet.0.get_mut(&id).expect("bound parked signal");
            car.body[offset]=value as u8;
            car.signals_touched=true;
            car.signal_correction=false;
            if slot==6 && value!=0 {self.population.hear_vehicle(car.at.tile(),150,ms)}
            car.lighting_update(slot)
        } else {
            let mut changes=vec![(key(id,slot),value)];
            if self.world.controls.get(key(id,3)).is_none() {
                changes.extend([(key(id,3),car.lighting_binding[0]),(key(id,4),car.lighting_binding[1])]);
            }
            let power=car.lamp_power(&self.world);
            let w=&mut self.world;
            if !w.controls.try_set_many(w.app.store(),&changes)? {return Ok(true)}
            let car=self.fleet.0.get_mut(&id).expect("bound parked car");
            car.apply_lighting(slot,value,power);
            car.lighting_update(slot)
        };
        for index in recipients {self.live[index].notify(update.clone())}
        // Preserve the existing operator allowlist and its per-connection budget.
        if self.script_packet(i,frame,ms).is_none() {
            self.live[i].script_until=self.live[i].script_until.max(ms).saturating_add(100);
        }
        Ok(true)
    }
}
pub(super) struct Charge {
    pub(super) start:usize,
    pub(super) end:usize,
    pub(super) image:Vec<u8>,
    part:u8,
    uses:i32,
    fraction:f32,
}

impl Car {
    fn battery_image(&self,w:&WorldHost<'_>,uses:Option<i32>,loads:u32,minutes:u64)->Option<Charge> {
        let dir=self.directory.as_ref()?;
        let (index,part)=dir.parts.iter().enumerate()
            .find(|(_,p)| &self.body[p.name.0..p.name.1]==b"Battery")?;
        let (start,end)=part.item?;
        let (uses,fraction,image)=w.pack.items.parked_drain(&self.body[start..end],uses,loads,minutes)?;
        Some(Charge{start:start.checked_sub(4)?,end,image,part:index as u8,uses,fraction})
    }

    fn drain_battery(&self,w:&WorldHost<'_>,minutes:u64,expired:bool)->Option<Charge> {
        let dir=self.directory.as_ref()?;
        let lights=dir.parts.iter().filter(|p| p.light.is_some_and(|at|self.body[at]!=0)
            && self.body[p.name.0..p.name.1].starts_with(b"Headlight")).count();
        let bar=dir.parts.iter().any(|p| &self.body[p.name.0..p.name.1]==b"lightbar" && p.condition>0);
        let loads=lights as u32 + u32::from(bar && self.body[dir.header+33]>0)
            + u32::from(bar && !expired && self.body[dir.header+34]>0);
        if loads==0 || !self.lamp_power(w) {return None}
        let previous=self.battery_overlay.as_ref().map(|x|x.uses);
        let charge=self.battery_image(w,previous,loads,minutes)?;
        let old=previous.or_else(||self.battery_image(w,None,0,0).map(|x|x.uses))?;
        (charge.uses<old).then_some(charge)
    }

    fn charge_frame(&self,charge:&Charge)->Vec<u8> {
        let mut frame=self.prefix(70);
        frame.extend(32u16.to_be_bytes());
        frame.extend(9u16.to_be_bytes());
        frame.extend([1,0,5,charge.part]);
        frame.extend(charge.fraction.to_be_bytes());
        frame.extend([255,255]);
        frame
    }
}

impl Host<'_> {
    pub(super) fn parked_sounds(&mut self,ms:u64) {
        let pulse=ms/1000!=self.elapsed/1000;
        let mut attracts=None;
        let world=&self.world;
        for (&id,car) in &mut self.fleet.0 {
            let Some(dir)=&car.directory else {continue};
            if car.signal_correction {
                let visible=|p:&Peer|p.cars.contains(&id) && !p.retiring_cars.contains(&id)
                    && p.downloads.ground_visible(car.chunk())
                    && world.viewer(p).is_some_and(|(_,pos,width)|pos.relevant(car.at,width));
                if !self.live.iter().any(|p|visible(p) && (p.overflow || p.out.len()>=64)) {
                    let update=car.lighting_update(6);
                    for p in &mut self.live {if visible(p) {p.notify(update.clone())}}
                    car.signal_correction=false;
                }
            }
            if pulse && matches!(car.body[dir.header+34],1..=3) && car.lamp_power(world)
                && dir.parts.iter().any(|p| &car.body[p.name.0..p.name.1]==b"lightbar" && p.condition>0)
                && *attracts.get_or_insert_with(||inventory::sandbox_values(world.pack.assets.sandbox())
                    .and_then(|opts|opts.get("SirenEffectsZombies").map(|v|v.eq_ignore_ascii_case(b"true")))
                    .unwrap_or(true))
            {
                self.population.hear_vehicle(car.at.tile(),100,ms);
            }
        }
    }
    pub(in crate::server) fn advance_parked_power(&mut self,previous:u64)->io::Result<()> {
        let w=&mut self.world;
        let minutes=w.clock.age_minutes().saturating_sub(previous);
        if minutes==0 || self.fleet.0.is_empty() || w.inventory.is_some() {return Ok(())}
        let limit=inventory::sandbox_values(w.pack.assets.sandbox())
            .and_then(|options|std::str::from_utf8(*options.get("SirenShutoffHours")?).ok()?.parse::<f64>().ok())
            .filter(|n|*n>0. && *n<=168.).unwrap_or(0.);
        for (&id,car) in &mut self.fleet.0 {
            // Unmodified parked saves are never enrolled by a clock tick.
            if w.controls.get(key(id,3)).is_none() {continue}
            let seconds=w.clock.age_seconds();
            let expired=limit>0. && w.controls.get(key(id,2)).is_some_and(|v| {
                v&3!=0 && seconds.saturating_sub((v/4) as u64) as f64>limit*3600.
            });
            let battery=car.drain_battery(w,minutes,expired);
            if !expired && battery.is_none() {continue}
            let mut recipients=Vec::new();
            let mut ready=true;
            for (index,peer) in self.live.iter().enumerate() {
                if peer.cars.contains(&id) && !peer.retiring_cars.contains(&id)
                    && peer.downloads.ground_visible(car.chunk())
                    && w.viewer(peer).is_some_and(|(_,at,width)|at.relevant(car.at,width))
                {
                    if peer.overflow || peer.out.len()>61 {ready=false; break}
                    recipients.push(index);
                }
            }
            if !ready {continue}
            let mut edits=Vec::with_capacity(2);
            if expired {edits.push((key(id,2),0))}
            if let Some(charge)=&battery {edits.push((key(id,5),i64::from(charge.uses)))}
            if !w.controls.try_set_many(w.app.store(),&edits)? {continue}
            let mut frames=Vec::with_capacity(3);
            if expired {
                car.apply_lighting(2,0,false);
                frames.push(car.lighting_update(2));
            }
            if let Some(charge)=battery {
                frames.push(car.charge_frame(&charge));
                if charge.uses==0 && let Some(dir)=&car.directory {
                    let on=car.body[dir.header+29];
                    car.apply_lighting(0,i64::from(on),false);
                    frames.push(car.lighting_update(0));
                }
                car.battery_overlay=Some(charge);
            }
            for index in recipients {
                for frame in &frames {self.live[index].notify(frame.clone())}
            }
        }
        Ok(())
    }
}
