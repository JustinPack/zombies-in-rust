//! v251 container addresses. Decoding a well-formed address is not a grant:
//! endpoint resolution separately checks the local player, physical inventory
//! tree, delivered world images and authenticated site directory.
use super::Position;

// Ordinals checked against the class fields, Java and translated enum order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum ContainerType {
    Undefined = 0,
    DeadBody = 1,
    WorldObject = 2,
    IsoObject = 3,
    ObjectContainer = 4,
    ObjectInVehicle = 5,
    Vehicle = 6,
    PlayerInventory = 7,
    InventoryContainer = 8,
    Floor = 9,
}
impl ContainerType {
    fn decode(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Undefined),
            1 => Some(Self::DeadBody),
            2 => Some(Self::WorldObject),
            3 => Some(Self::IsoObject),
            4 => Some(Self::ObjectContainer),
            5 => Some(Self::ObjectInVehicle),
            6 => Some(Self::Vehicle),
            7 => Some(Self::PlayerInventory),
            8 => Some(Self::InventoryContainer),
            9 => Some(Self::Floor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum TransactionState {
    Reject = 0,
    Request = 1,
    Accept = 2,
    Done = 3,
}
impl TransactionState {
    pub(super) fn decode(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Reject),
            1 => Some(Self::Request),
            2 => Some(Self::Accept),
            3 => Some(Self::Done),
            _ => None,
        }
    }
}

type Square = (i32, i32, i8);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Address<'a> {
    Undefined,
    Player(i16),
    Bag(i16, i32),
    Corpse(Square, i16),
    GroundItem(Square, i32),
    Object(Square, i16),
    Furniture(Square, i16, i16),
    Vehicle(Square, i16, i16),
    VehicleBag(Square, i16, i16, i32),
    // Preserve network byte order, without allocating from remote counts.
    Floor(Square, &'a [[u8; 8]]),
}
fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (a, rest) = b.split_at_checked(N)?;
    *b = rest;
    a.try_into().ok()
}
fn short(b: &mut &[u8]) -> Option<i16> {
    Some(i16::from_be_bytes(take(b)?))
}
fn int(b: &mut &[u8]) -> Option<i32> {
    Some(i32::from_be_bytes(take(b)?))
}
fn square(b: &mut &[u8]) -> Option<Square> {
    Some((int(b)?, int(b)?, take::<1>(b)?[0] as i8))
}
impl<'a> Address<'a> {
    pub(super) fn read(input: &mut &'a [u8]) -> Option<Self> {
        let mut b = *input;
        let result = match ContainerType::decode(take::<1>(&mut b)?[0])? {
            ContainerType::Undefined => Self::Undefined,
            ContainerType::PlayerInventory => Self::Player(short(&mut b)?),
            ContainerType::InventoryContainer => Self::Bag(short(&mut b)?, int(&mut b)?),
            ContainerType::DeadBody => Self::Corpse(square(&mut b)?, short(&mut b)?),
            ContainerType::WorldObject => Self::GroundItem(square(&mut b)?, int(&mut b)?),
            ContainerType::IsoObject => Self::Object(square(&mut b)?, short(&mut b)?),
            ContainerType::ObjectContainer => {
                Self::Furniture(square(&mut b)?, short(&mut b)?, short(&mut b)?)
            }
            ContainerType::Vehicle => {
                Self::Vehicle(square(&mut b)?, short(&mut b)?, short(&mut b)?)
            }
            ContainerType::ObjectInVehicle => Self::VehicleBag(
                square(&mut b)?,
                short(&mut b)?,
                short(&mut b)?,
                int(&mut b)?,
            ),
            ContainerType::Floor => {
                let pos = square(&mut b)?;
                let n = usize::try_from(take::<1>(&mut b)?[0] as i8).ok()?;
                let (pairs, rest) = b.split_at_checked(n * 8)?;
                b = rest;
                Self::Floor(pos, pairs.as_chunks::<8>().0)
            }
        };
        *input = b;
        Some(result)
    }
    pub(super) fn write(self, out: &mut Vec<u8>) -> Option<()> {
        use ContainerType as Tag;
        let location = |out: &mut Vec<u8>, kind: Tag, (x, y, z): Square| {
            out.push(kind as u8);
            out.extend(x.to_be_bytes());
            out.extend(y.to_be_bytes());
            out.push(z as u8);
        };
        match self {
            Self::Undefined => out.push(Tag::Undefined as u8),
            Self::Player(id) => out.extend(player(id)),
            Self::Bag(id, item) => {
                out.push(Tag::InventoryContainer as u8);
                out.extend(id.to_be_bytes());
                out.extend(item.to_be_bytes());
            }
            Self::Corpse(pos, index) => {
                location(out, Tag::DeadBody, pos);
                out.extend(index.to_be_bytes());
            }
            Self::GroundItem(pos, item) => {
                location(out, Tag::WorldObject, pos);
                out.extend(item.to_be_bytes());
            }
            Self::Object(pos, index) => {
                location(out, Tag::IsoObject, pos);
                out.extend(index.to_be_bytes());
            }
            Self::Furniture(pos, index, slot) => out.extend(furniture(pos, index, slot)),
            Self::Vehicle(pos, id, part) => {
                location(out, Tag::Vehicle, pos);
                out.extend(id.to_be_bytes());
                out.extend(part.to_be_bytes());
            }
            Self::VehicleBag(pos, id, part, item) => {
                location(out, Tag::ObjectInVehicle, pos);
                out.extend(id.to_be_bytes());
                out.extend(part.to_be_bytes());
                out.extend(item.to_be_bytes());
            }
            Self::Floor(pos, pairs) => {
                let n = i8::try_from(pairs.len()).ok()?;
                location(out, Tag::Floor, pos);
                if n == 1 {
                    out.push(0);
                } else {
                    out.push(n as u8);
                    out.extend_from_slice(pairs.as_flattened());
                }
            }
        }
        Some(())
    }
    pub(super) fn resolve(
        self,
        lookup: impl FnOnce(&[u8; 14]) -> Option<u16>,
    ) -> Option<Option<u16>> {
        match self {
            Self::Player(0) => Some(None),
            Self::Furniture(pos, index, slot) => lookup(&furniture(pos, index, slot)).map(Some),
            _ => None,
        }
    }
}
pub(super) fn player(id: i16) -> [u8; 3] {
    let [hi, lo] = id.to_be_bytes();
    [ContainerType::PlayerInventory as u8, hi, lo]
}
pub(super) fn furniture((x, y, z): Square, index: i16, slot: i16) -> [u8; 14] {
    let mut b = [0; 14];
    b[0] = ContainerType::ObjectContainer as u8;
    b[1..5].copy_from_slice(&x.to_be_bytes());
    b[5..9].copy_from_slice(&y.to_be_bytes());
    b[9] = z as u8;
    b[10..12].copy_from_slice(&index.to_be_bytes());
    b[12..14].copy_from_slice(&slot.to_be_bytes());
    b
}

pub(super) fn overlay_target(mut input: &[u8]) -> Option<[u8; 14]> {
    if take::<1>(&mut input)? != [1] {
        return None;
    }
    let slot = short(&mut input)?;
    let tile = square(&mut input)?;
    let len = usize::try_from(short(&mut input)?).ok()?;
    let (name, rgba) = input.split_at_checked(len)?;
    if len > 256 || !name.is_ascii() || rgba.len() != 16 {
        return None;
    }
    for &value in rgba.as_chunks::<4>().0 {
        if !f32::from_be_bytes(value).is_finite() {
            return None;
        }
    }
    Some(furniture(tile, slot, 0))
}

// A valid request can become stale while movement and container packets are
// in flight. None means no exploration is authorized, not a protocol failure.
pub(super) fn container_request(mut input: &[u8], pos: Position) -> Result<Option<Address<'_>>, &'static str> {
    if !matches!(short(&mut input), Some(0 | -1)) {
        return Err("invalid player slot");
    }
    let address = Address::read(&mut input).ok_or("invalid container address")?;
    if !input.is_empty() {
        return Err("trailing container data");
    }
    let ((x,y,z), reach) = match address {
        Address::Furniture(tile, _, _) => (tile, 4),
        Address::Corpse(tile, k) if (0..=127).contains(&k) => (tile, 1),
        Address::GroundItem(tile, root) if root > 0 => (tile, 1),
        Address::Vehicle(tile, id, slot) if id >= 0 && slot >= 0 => (tile, 5),
        Address::VehicleBag(tile, id, slot, root) if id >= 0 && slot >= 0 && root > 0 => (tile, 5),
        // IsoObject has containerIndex=-1 in the stock client. It must not
        // alias compartment zero and roll loot in a different container.
        // Other decoded addresses have no procedural site in this host.
        _ => return Ok(None),
    };
    Ok((i32::from(z) == pos.tile().2
        && x.abs_diff(pos.x.into()) <= reach
        && y.abs_diff(pos.y.into()) <= reach).then_some(address))
}

pub(in crate::server) fn accept_container_request(input: &[u8], pos: Position) -> bool {
    match container_request(input, pos) {
        Ok(_) => true,
        Err(reason) => {
            eprintln!("Refused RequestItemsForContainer: {reason}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos() -> Position { Position { x: 100, y: 200, z: 0.0 } }

    #[test]
    fn stock_seventeen_byte_requests_do_not_disconnect() {
        // Header 86 00 86 + ConnectionPlayer(short) + ContainerID(12 bytes).
        let corpse = [0, 0, 1, 0, 0, 0, 100, 0, 0, 0, 200, 0, 0, 2];
        let object = [0, 0, 3, 0, 0, 0, 100, 0, 0, 0, 200, 0, 0, 2];
        assert_eq!(container_request(&corpse, pos()), Ok(Some(Address::Corpse((100, 200, 0), 2))));
        assert_eq!(container_request(&object, pos()), Ok(None));
        assert!(accept_container_request(&object, pos()));
        // A request arriving after the player moves cannot explore or kick.
        let moved = Position { x: 102, ..pos() };
        assert_eq!(container_request(&corpse, moved), Ok(None));
        assert!(accept_container_request(&corpse, moved));
    }

    #[test]
    fn exploration_requires_reach_and_preserves_compartment() {
        let mut body = vec![0, 0];
        body.extend(furniture((104, 200, 0), 3, 1));
        assert_eq!(container_request(&body, pos()), Ok(Some(Address::Furniture((104, 200, 0), 3, 1))));
        assert_eq!(container_request(&body, Position { x: 99, ..pos() }), Ok(None));
        assert_eq!(container_request(&body, Position { z: 1.0, ..pos() }), Ok(None));
    }

    #[test]
    fn malformed_requests_are_rejected() {
        let body = [0, 0, 1, 0, 0, 0, 100, 0, 0, 0, 200, 0, 0, 2];
        for len in 0..body.len() {
            assert!(container_request(&body[..len], pos()).is_err());
        }
        let mut bad = body.to_vec();
        bad.push(0);
        assert_eq!(container_request(&bad, pos()), Err("trailing container data"));
        bad = body.to_vec();
        bad[1] = 1;
        assert_eq!(container_request(&bad, pos()), Err("invalid player slot"));
        bad = body.to_vec();
        bad[2] = 255;
        assert_eq!(container_request(&bad, pos()), Err("invalid container address"));
    }
}
