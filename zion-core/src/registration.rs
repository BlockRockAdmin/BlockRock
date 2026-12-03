use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

#[derive(Clone, Default)]
pub enum RegistrationPolicy {
    #[default]
    Closed,
    Admin([u8; 32]),
    Open,
}

impl RegistrationPolicy {
    pub fn from_config(policy: &str, token: Option<&str>) -> Result<Self, String> {
        match policy {
            "admin" => Ok(token
                .filter(|token| !token.is_empty())
                .map_or(Self::Closed, |token| {
                    Self::Admin(Sha256::digest(token.as_bytes()).into())
                })),
            "open" => Ok(Self::Open),
            _ => Err("REGISTRATION_POLICY must be 'admin' or 'open'".into()),
        }
    }

    pub fn allows_request(&self, token: Option<&str>) -> bool {
        match self {
            Self::Closed => false,
            Self::Open => true,
            Self::Admin(expected) => token.is_some_and(|token| {
                let supplied: [u8; 32] = Sha256::digest(token.as_bytes()).into();
                bool::from(expected.ct_eq(&supplied))
            }),
        }
    }

    pub fn allows_gossip(&self) -> bool {
        matches!(self, Self::Open)
    }
}
