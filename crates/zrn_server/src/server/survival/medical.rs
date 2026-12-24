//! Consent and BodyDamageSync are separate stock exchanges. Neither a
//! request nor a guessed online ID is permission to read another body.
use super::*;

#[derive(Clone, Copy)]
enum Stage {
    Pending,
    Accepted,
    Watching,
}
struct Exam {
    doctor: Connection,
    patient: Connection,
    until: u64,
    stage: Stage,
    sample_at: u64,
    ticket: u64,
    previous: body::ExamState,
}
#[derive(Default)]
pub(super) struct Clinic(Vec<Exam>, u64);
impl Clinic {
    pub(super) fn forget(&mut self, link: Connection) {
        self.0.retain(|e| e.doctor != link && e.patient != link);
    }
}
fn close(a: Position, b: Position) -> bool {
    a.x.abs_diff(b.x) <= 2 && a.y.abs_diff(b.y) <= 2 && (a.z - b.z).abs() < 1.
}
fn participants(
    world: &WorldHost<'_>,
    live: &[Peer],
    e: &Exam,
) -> Option<(usize, Identity, Identity)> {
    let find = |link| {
        live.iter().enumerate().find_map(|(i, p)| {
            let (id, pos, _) = world.viewer(p)?;
            (p.link == link).then_some((i, id, pos))
        })
    };
    let (i, doctor, a) = find(e.doctor)?;
    let (_, patient, b) = find(e.patient)?;
    close(a, b).then_some((i, doctor, patient))
}
fn notify(kind: u8, sender: Identity, destination: Identity) -> Vec<u8> {
    let mut frame = vec![134, 0, kind];
    frame.extend(sender.online().to_be_bytes());
    frame.extend(destination.online().to_be_bytes());
    frame
}
impl Host<'_> {
    // A second consent exchange, even with the same two live connections,
    // cannot revive an action that was started while the first was open.
    pub(in crate::server) fn examination_ticket(
        &self,
        doctor: Connection,
        patient: Connection,
    ) -> Option<u64> {
        self.survival.clinic.0.iter().find_map(|exam| {
            if exam.doctor != doctor
                || exam.patient != patient
                || !matches!(exam.stage, Stage::Watching)
                || exam.previous.is_empty()
            {
                return None;
            }
            participants(&self.world, &self.live, exam)?;
            Some(exam.ticket)
        })
    }
    pub(in crate::server) fn medical(&mut self, i: usize, frame: &[u8], ms: u64) -> bool {
        let (kind, other) = match *frame {
            [134, 0, k @ 35..=37, 0, 0, hi, lo] => (k, i16::from_be_bytes([hi, lo])),
            [134, 0, 24, k @ 0..=1, 0, 0, hi, lo] => (k, i16::from_be_bytes([hi, lo])),
            // UPDATE and remote local slots are never client authority.
            _ => return false,
        };
        let Some((from, pos, _)) = self.world.viewer(&self.live[i]) else {
            return false;
        };
        let Some((j, to, there)) = self.live.iter().enumerate().find_map(|(j, p)| {
            let (to, there, _) = self.world.viewer(p)?;
            (i != j && to.online() == other).then_some((j, to, there))
        }) else {
            return true;
        };
        let (doctor, patient) = if matches!(kind, 36 | 37) {
            (self.live[j].link, self.live[i].link)
        } else {
            (self.live[i].link, self.live[j].link)
        };
        let list = &mut self.survival.clinic.0;
        list.retain(|e| ms < e.until);
        let found = list
            .iter()
            .position(|e| e.doctor == doctor && e.patient == patient);
        if !close(pos, there) || kind == 1 || kind == 37 {
            if let Some(n) = found {
                list.remove(n);
            }
            return true;
        }
        match (kind, found) {
            (35, None) => {
                list.push(Exam {
                    doctor,
                    patient,
                    until: ms.saturating_add(30_000),
                    stage: Stage::Pending,
                    sample_at: 0,
                    ticket: 0,
                    previous: body::ExamState::default(),
                });
                self.live[j].notify(notify(35, from, to));
            }
            (36, Some(n)) if matches!(list[n].stage, Stage::Pending) => {
                list[n].stage = Stage::Accepted;
                list[n].until = ms.saturating_add(30_000);
                self.live[j].notify(notify(36, from, to));
            }
            (0, Some(n)) if matches!(list[n].stage, Stage::Accepted) => {
                let Some(ticket) = self.survival.clinic.1.checked_add(1) else {
                    return true;
                };
                self.survival.clinic.1 = ticket;
                list[n].ticket = ticket;
                list[n].stage = Stage::Watching;
                list[n].until = u64::MAX;
                self.examinations(ms);
            }
            _ => (),
        }
        true
    }
    pub(in crate::server) fn examinations(&mut self, ms: u64) {
        let world = &self.world;
        let live = &mut self.live;
        let lives = &self.survival.lives;
        self.survival.clinic.0.retain_mut(|e| {
            if ms >= e.until {
                return false;
            }
            let Some((i, doctor, patient)) = participants(world, live, e) else {
                return false;
            };
            if !matches!(e.stage, Stage::Watching) || ms < e.sample_at {
                return true;
            }
            e.sample_at = ms.saturating_add(500);
            let Some(life) = lives.get(&patient.owner) else {
                return false;
            };
            let body = &world.records[&patient.owner].profile.as_ref().unwrap().body;
            let fields = life.layout.examination(body, &life.vitals, &mut e.previous);
            let mut header = vec![134, 0, 24, 2];
            header.extend(doctor.online().to_be_bytes());
            header.extend(patient.online().to_be_bytes());
            let mut out = header.clone();
            // Each frame has its own final marker. Don't split a part,
            // string or float across the stock 1024-byte update buffer.
            for field in &fields {
                if out.len() + field.len() + 1 > 1024 {
                    out.push(65);
                    live[i].notify(out);
                    out = header.clone();
                }
                out.extend(field);
            }
            if out.len() > header.len() {
                out.push(65);
                live[i].notify(out);
            }
            true
        });
    }
}
