use crate::logging::LogLevel;

#[derive(Clone, Debug)]
pub struct LogInfo {
    pub timestamp: time::UtcDateTime,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Clone, Debug)]
pub enum LogCommand {
    Log(LogInfo),
    SetLogFormat(String),
    SetLogLevel(LogLevel),
    SetTimeFormat(String),
    SetEnable(bool),
    SetDefaultLogger(bool),
    SetUseColorOutput(bool),
}
