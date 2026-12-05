//! A plain CBOR reader for the tests, independent of the decoder: every
//! item with the byte where it starts, so a refusal's position can be
//! looked up and its reason confirmed.

#![allow(dead_code)]

#[derive(Debug, Clone)]
pub struct Node {
    pub at: usize,
    pub end: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Uint(u64),
    Nint(u64),
    Bytes(Vec<u8>),
    Text(Vec<u8>),
    Array(Vec<Node>),
    Map(Vec<(Node, Node)>),
    Tag(u64, Box<Node>),
    Simple(u8),
    Float,
}

/// The first item of `b`, or `None` when it is not well-formed CBOR.
pub fn parse(b: &[u8]) -> Option<Node> {
    item(b, 0, 0)
}

fn arg(b: &[u8], at: usize) -> Option<(u8, Option<u64>, usize)> {
    let first = *b.get(at)?;
    let (major, info) = (first >> 5, first & 31);
    let (n, len) = match info {
        0..=23 => return Some((major, Some(u64::from(info)), at + 1)),
        24 => (1, 1),
        25 => (2, 2),
        26 => (4, 4),
        27 => (8, 8),
        31 => return Some((major, None, at + 1)),
        _ => return None,
    };
    let _ = n;
    let mut v = 0u64;
    for i in 0..len {
        v = v << 8 | u64::from(*b.get(at + 1 + i)?);
    }
    Some((major, Some(v), at + 1 + len))
}

fn item(b: &[u8], at: usize, depth: usize) -> Option<Node> {
    if depth > 600 {
        return None;
    }
    let (major, a, mut next) = arg(b, at)?;
    let kind = match (major, a) {
        (0, Some(v)) => Kind::Uint(v),
        (1, Some(v)) => Kind::Nint(v),
        (2 | 3, Some(n)) => {
            let end = next.checked_add(usize::try_from(n).ok()?)?;
            let bytes = b.get(next..end)?.to_vec();
            next = end;
            if major == 2 {
                Kind::Bytes(bytes)
            } else {
                Kind::Text(bytes)
            }
        }
        (2 | 3, None) => {
            let mut all = Vec::new();
            loop {
                if *b.get(next)? == 0xff {
                    next += 1;
                    break;
                }
                let (m, n, start) = arg(b, next)?;
                if m != major {
                    return None;
                }
                let end = start.checked_add(usize::try_from(n?).ok()?)?;
                all.extend_from_slice(b.get(start..end)?);
                next = end;
            }
            if major == 2 {
                Kind::Bytes(all)
            } else {
                Kind::Text(all)
            }
        }
        (4, n) => {
            let mut items = Vec::new();
            loop {
                match n {
                    Some(n) if items.len() as u64 == n => break,
                    None if *b.get(next)? == 0xff => {
                        next += 1;
                        break;
                    }
                    _ => {}
                }
                let i = item(b, next, depth + 1)?;
                next = i.end;
                items.push(i);
            }
            Kind::Array(items)
        }
        (5, n) => {
            let mut pairs = Vec::new();
            loop {
                match n {
                    Some(n) if pairs.len() as u64 == n => break,
                    None if *b.get(next)? == 0xff => {
                        next += 1;
                        break;
                    }
                    _ => {}
                }
                let k = item(b, next, depth + 1)?;
                let v = item(b, k.end, depth + 1)?;
                next = v.end;
                pairs.push((k, v));
            }
            Kind::Map(pairs)
        }
        (6, Some(t)) => {
            let inner = item(b, next, depth + 1)?;
            next = inner.end;
            Kind::Tag(t, Box::new(inner))
        }
        (7, Some(v)) => match b[at] & 31 {
            25..=27 => Kind::Float,
            _ => Kind::Simple(v as u8),
        },
        _ => return None,
    };
    Some(Node {
        at,
        end: next,
        kind,
    })
}

impl Node {
    /// Same decoded value, whatever the encoding.
    pub fn same(&self, other: &Node) -> bool {
        match (&self.kind, &other.kind) {
            (Kind::Uint(a), Kind::Uint(b)) | (Kind::Nint(a), Kind::Nint(b)) => a == b,
            (Kind::Bytes(a), Kind::Bytes(b)) | (Kind::Text(a), Kind::Text(b)) => a == b,
            (Kind::Array(a), Kind::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y))
            }
            (Kind::Map(a), Kind::Map(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b)
                        .all(|((k, v), (l, w))| k.same(l) && v.same(w))
            }
            (Kind::Tag(s, x), Kind::Tag(t, y)) => s == t && x.same(y),
            (Kind::Simple(a), Kind::Simple(b)) => a == b,
            _ => false,
        }
    }

    /// The value under unsigned key `k`, for a map.
    pub fn get(&self, k: u64) -> Option<&Node> {
        match &self.kind {
            Kind::Map(pairs) => pairs
                .iter()
                .find(|(key, _)| matches!(key.kind, Kind::Uint(v) if v == k))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    /// Items of an array, looking through tag 258.
    pub fn items(&self) -> Option<&[Node]> {
        match &self.kind {
            Kind::Array(items) => Some(items),
            Kind::Tag(258, inner) => inner.items(),
            _ => None,
        }
    }

    /// The items holding byte `at`, outermost first.
    pub fn containing(&self, at: usize) -> Vec<&Node> {
        if at < self.at || at >= self.end {
            return vec![];
        }
        let children: Vec<&Node> = match &self.kind {
            Kind::Array(items) => items.iter().collect(),
            Kind::Map(pairs) => pairs.iter().flat_map(|(k, v)| [k, v]).collect(),
            Kind::Tag(_, inner) => vec![inner.as_ref()],
            _ => vec![],
        };
        let mut path = vec![self];
        if let Some(deeper) = children
            .iter()
            .map(|c| c.containing(at))
            .find(|p| !p.is_empty())
        {
            path.extend(deeper);
        }
        path
    }

    /// The chain of items from this one down to the item starting at `at`
    /// (map keys included), outermost first.
    pub fn path_to(&self, at: usize) -> Option<Vec<&Node>> {
        if self.at == at {
            return Some(vec![self]);
        }
        if at < self.at || at >= self.end {
            return None;
        }
        let children: Vec<&Node> = match &self.kind {
            Kind::Array(items) => items.iter().collect(),
            Kind::Map(pairs) => pairs.iter().flat_map(|(k, v)| [k, v]).collect(),
            Kind::Tag(_, inner) => vec![inner.as_ref()],
            _ => vec![],
        };
        for c in children {
            if let Some(mut path) = c.path_to(at) {
                path.insert(0, self);
                return Some(path);
            }
        }
        None
    }
}
