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

pub(in crate::server) fn nearby_container(mut input: &[u8], pos: Position) -> bool {
    if !matches!(short(&mut input), Some(0 | -1)) {
        return false;
    }
    let Some(address) = Address::read(&mut input) else { return false };
    let ((x,y,z), reach) = match address {
        Address::Furniture(tile, _, _) => (tile, 4),
        Address::Corpse(tile, k) if (0..=127).contains(&k) => (tile, 1),
        Address::GroundItem(tile, root) if root > 0 => (tile, 1),
        Address::Vehicle(tile, id, slot) if id >= 0 && slot >= 0 => (tile, 5),
        Address::VehicleBag(tile, id, slot, root) if id >= 0 && slot >= 0 && root > 0 => (tile, 5),
        _ => return false,
    };
    input.is_empty()
        && i32::from(z) == pos.tile().2
        && x.abs_diff(pos.x.into()) <= reach
        && y.abs_diff(pos.y.into()) <= reach
}
