use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[repr(u16)]
pub enum ServerError {
    InvalidToken = 4000,
    CheckDeviceClock = 4001,
    TokenExpired = 4002,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerErrorError {
    InvalidServerError(u16),
}

impl TryFrom<u16> for ServerError {
    type Error = ServerErrorError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        match value {
            4000 => Ok(ServerError::InvalidToken),
            4001 => Ok(ServerError::CheckDeviceClock),
            4002 => Ok(ServerError::TokenExpired),
            _ => Err(ServerErrorError::InvalidServerError(value)),
        }
    }
}

impl ServerError {
    pub fn code(self) -> u16 {
        self as u16
    }
}
