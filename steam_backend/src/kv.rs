use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Node(Vec<KeyValue>),
    String(String),
    Int32(i32),
    Float32(f32),
    Pointer(u32),
    Color(u32),
    UInt64(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeyValue {
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum KvError {
    #[error("unexpected end of data at offset {0}")]
    Truncated(usize),
    #[error("unsupported value type {kind} at offset {offset}")]
    UnsupportedType { kind: u8, offset: usize },
    #[error("{0} trailing bytes after root node")]
    TrailingData(usize),
}

const END: u8 = 8;

impl KeyValue {
    pub fn parse(bytes: &[u8]) -> Result<KeyValue, KvError> {
        let mut reader = Reader { bytes, pos: 0 };
        let children = reader.node()?;
        let trailing = bytes.len() - reader.pos;
        if trailing != 0 {
            return Err(KvError::TrailingData(trailing));
        }
        Ok(KeyValue {
            name: String::new(),
            value: Value::Node(children),
        })
    }

    pub fn children(&self) -> &[KeyValue] {
        match &self.value {
            Value::Node(children) => children,
            _ => &[],
        }
    }

    pub fn get(&self, key: &str) -> Option<&KeyValue> {
        self.children()
            .iter()
            .find(|child| child.name.eq_ignore_ascii_case(key))
    }

    pub fn path(&self, keys: &[&str]) -> Option<&KeyValue> {
        keys.iter().try_fold(self, |node, key| node.get(key))
    }

    pub fn as_string(&self) -> Option<String> {
        match &self.value {
            Value::Node(_) => None,
            Value::String(s) => Some(s.clone()),
            Value::Int32(v) => Some(v.to_string()),
            Value::Float32(v) => Some(v.to_string()),
            Value::Pointer(v) | Value::Color(v) => Some(v.to_string()),
            Value::UInt64(v) => Some(v.to_string()),
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match &self.value {
            Value::String(s) => s.trim().parse().ok(),
            Value::Int32(v) => Some(*v),
            Value::Float32(v) => Some(*v as i32),
            Value::UInt64(v) => Some((*v & 0xFFFF_FFFF) as u32 as i32),
            _ => None,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        match &self.value {
            Value::String(s) => s.trim().parse().ok(),
            Value::Int32(v) => Some(*v as f32),
            Value::Float32(v) => Some(*v),
            Value::UInt64(v) => Some((*v & 0xFFFF_FFFF) as f32),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match &self.value {
            Value::String(s) => s.trim().parse::<i32>().ok().map(|v| v != 0),
            Value::Int32(v) => Some(*v != 0),
            Value::Float32(v) => Some(*v as i32 != 0),
            Value::UInt64(v) => Some(*v != 0),
            _ => None,
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], KvError> {
        let end = self.pos + N;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(KvError::Truncated(self.pos))?;
        self.pos = end;
        Ok(slice.try_into().expect("slice length matches"))
    }

    fn string(&mut self) -> Result<String, KvError> {
        let rest = &self.bytes[self.pos..];
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(KvError::Truncated(self.bytes.len()))?;
        let value = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Ok(value)
    }

    fn node(&mut self) -> Result<Vec<KeyValue>, KvError> {
        let mut children = Vec::new();
        loop {
            let offset = self.pos;
            let [kind] = self.take::<1>()?;
            if kind == END {
                return Ok(children);
            }
            let name = self.string()?;
            let value = match kind {
                0 => Value::Node(self.node()?),
                1 => Value::String(self.string()?),
                2 => Value::Int32(i32::from_le_bytes(self.take()?)),
                3 => Value::Float32(f32::from_le_bytes(self.take()?)),
                4 => Value::Pointer(u32::from_le_bytes(self.take()?)),
                6 => Value::Color(u32::from_le_bytes(self.take()?)),
                7 => Value::UInt64(u64::from_le_bytes(self.take()?)),
                kind => return Err(KvError::UnsupportedType { kind, offset }),
            };
            children.push(KeyValue { name, value });
        }
    }
}

#[cfg(test)]
pub(crate) mod build {
    pub struct Writer(pub Vec<u8>);

    impl Writer {
        pub fn new() -> Self {
            Writer(Vec::new())
        }

        fn header(&mut self, kind: u8, name: &str) -> &mut Self {
            self.0.push(kind);
            self.0.extend_from_slice(name.as_bytes());
            self.0.push(0);
            self
        }

        pub fn open(&mut self, name: &str) -> &mut Self {
            self.header(0, name)
        }

        pub fn close(&mut self) -> &mut Self {
            self.0.push(8);
            self
        }

        pub fn string(&mut self, name: &str, value: &str) -> &mut Self {
            self.header(1, name);
            self.0.extend_from_slice(value.as_bytes());
            self.0.push(0);
            self
        }

        pub fn int(&mut self, name: &str, value: i32) -> &mut Self {
            self.header(2, name);
            self.0.extend_from_slice(&value.to_le_bytes());
            self
        }

        pub fn float(&mut self, name: &str, value: f32) -> &mut Self {
            self.header(3, name);
            self.0.extend_from_slice(&value.to_le_bytes());
            self
        }

        pub fn finish(&mut self) -> Vec<u8> {
            self.0.push(8);
            std::mem::take(&mut self.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::build::Writer;
    use super::*;

    #[test]
    fn parses_nested_nodes_with_case_insensitive_lookup() {
        let bytes = Writer::new()
            .open("440")
            .string("Name", "Team")
            .int("count", 7)
            .float("ratio", 1.5)
            .close()
            .finish();
        let root = KeyValue::parse(&bytes).unwrap();
        let game = root.get("440").unwrap();
        assert_eq!(
            game.get("name").unwrap().as_string().as_deref(),
            Some("Team")
        );
        assert_eq!(root.path(&["440", "COUNT"]).unwrap().as_i32(), Some(7));
        assert_eq!(game.get("ratio").unwrap().as_f32(), Some(1.5));
        assert_eq!(game.get("ratio").unwrap().as_i32(), Some(1));
        assert!(root.path(&["440", "missing"]).is_none());
    }

    #[test]
    fn converts_strings_like_the_original_tool() {
        let bytes = Writer::new()
            .string("flag", "1")
            .string("num", "-12")
            .string("word", "yes")
            .finish();
        let root = KeyValue::parse(&bytes).unwrap();
        assert_eq!(root.get("flag").unwrap().as_bool(), Some(true));
        assert_eq!(root.get("num").unwrap().as_i32(), Some(-12));
        assert_eq!(root.get("num").unwrap().as_f32(), Some(-12.0));
        assert_eq!(root.get("word").unwrap().as_bool(), None);
    }

    #[test]
    fn rejects_truncated_and_trailing_data() {
        let mut bytes = Writer::new().open("a").int("b", 1).close().finish();
        assert!(matches!(
            KeyValue::parse(&bytes[..bytes.len() - 3]),
            Err(KvError::Truncated(_))
        ));
        bytes.push(0);
        assert_eq!(KeyValue::parse(&bytes), Err(KvError::TrailingData(1)));
        assert!(matches!(
            KeyValue::parse(&[5, b'x', 0, 0, 8]),
            Err(KvError::UnsupportedType { kind: 5, .. })
        ));
    }
}
