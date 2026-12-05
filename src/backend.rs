#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Achievement(bool),
    Integer(i32),
    Float(f32),
}

impl Value {
    pub fn display(&self) -> String {
        match self {
            Self::Achievement(true) => "Unlocked".into(),
            Self::Achievement(false) => "Locked".into(),
            Self::Integer(n) => n.to_string(),
            Self::Float(n) => n.to_string(),
        }
    }

    pub fn parse_stat(&self, text: &str) -> Result<Self, &'static str> {
        match self {
            Self::Integer(_) => text
                .trim()
                .parse()
                .map(Self::Integer)
                .map_err(|_| "Enter a whole number in the 32-bit signed range."),
            Self::Float(_) => text
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Self::Float)
                .ok_or("Enter a finite decimal number."),
            Self::Achievement(_) => Err("This entry is an achievement."),
        }
    }
}

pub struct Entry {
    pub key: String,
    pub name: String,
    pub description: String,
    pub protected: bool,
    pub value: Value,
}

pub struct Change {
    pub key: String,
    pub value: Value,
}

pub fn load(_app_id: u32) -> Result<Vec<Entry>, String> {
    Err("The Steam backend is unavailable in this build.".into())
}

pub fn save(_app_id: u32, _changes: Vec<Change>) -> Result<(), String> {
    Err("The Steam backend is unavailable in this build.".into())
}
