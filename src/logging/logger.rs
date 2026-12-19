use crate::logging::{LogInfo, LogLevel};
use time::format_description::{self, OwnedFormatItem};
use tokio::io::AsyncWriteExt;

enum FormatPart {
    Literal(String),
    Level,
    Timestamp,
    Message,
}
pub struct Logger {
    level: LogLevel,
    log_format: String,
    date_time_format: OwnedFormatItem,
    format_parts: Vec<FormatPart>,
    use_color_output: bool,
    stdout: tokio::io::Stdout,
    stderr: tokio::io::Stderr,
}
impl Default for Logger {
    fn default() -> Self {
        let mut log = Logger {
            level: LogLevel::Info,
            log_format: "[{level}] {timestamp} {message}".to_string(),
            date_time_format: format_description::parse_strftime_owned("%Y-%m-%d %H:%M:%S").expect("valid default timestamp format"),
            format_parts: Vec::new(),
            use_color_output: true,
            stdout: tokio::io::stdout(),
            stderr: tokio::io::stderr(),
        };
        log.format_parts = Self::parse_format(&log.log_format);
        log
    }
}

impl Logger {
    pub fn new() -> Self {
        Self::default()
    }
    /// write a log message
    pub async fn write_log(&mut self, log_info: &LogInfo) {
        if self.should_log(&log_info.level) {
            self.output_log_aysnc(log_info).await;
        }
    }
    pub fn should_log(&self, level: &LogLevel) -> bool {
        // hide Debug in release build
        #[cfg(not(debug_assertions))]
        if *level == LogLevel::Debug {
            return false;
        }
        level >= &self.level
    }
    /// get the current timestamp as a string
    fn get_timestamp(&self, log_info: &LogInfo) -> String {
        log_info.timestamp.format(&self.date_time_format).unwrap_or_else(|_| log_info.timestamp.to_string())
    }
    pub fn set_level(&mut self, level: LogLevel) {
        self.level = level;
    }
    pub fn set_use_color_output(&mut self, use_color: bool) {
        self.use_color_output = use_color;
    }
    pub fn set_log_format(&mut self, format: impl Into<String>) {
        self.log_format = format.into();
        self.format_parts = Self::parse_format(&self.log_format);
    }

    pub fn set_date_time_format(&mut self, format: impl Into<String>) {
        if let Ok(parsed) = Self::parse_time_format(&format.into()) {
            self.date_time_format = parsed;
        }
    }

    fn parse_time_format(format: &str) -> Result<OwnedFormatItem, time::error::InvalidFormatDescription> {
        // Preserve the documented millisecond extension to strftime.
        let mut items = Vec::new();
        let mut start = 0;
        for (index, _) in format.match_indices("%.3f") {
            if format[..index].bytes().rev().take_while(|&b| b == b'%').count() % 2 == 1 {
                continue;
            }
            items.extend(format_description::parse_strftime_borrowed(&format[start..index])?);
            items.extend(format_description::parse_borrowed::<2>(".[subsecond digits:3]")?);
            start = index + "%.3f".len();
        }
        items.extend(format_description::parse_strftime_borrowed(&format[start..])?);
        Ok(items.into())
    }

    fn parse_format(format: &str) -> Vec<FormatPart> {
        let mut parts = Vec::new();
        let mut remaining = format;

        while let Some(pos) = remaining.find('{') {
            if pos > 0 {
                parts.push(FormatPart::Literal(remaining[..pos].to_string()));
            }
            let rest = &remaining[pos..];

            if let Some(stripped) = rest.strip_prefix("{level}") {
                parts.push(FormatPart::Level);
                remaining = stripped;
            } else if let Some(stripped) = rest.strip_prefix("{timestamp}") {
                parts.push(FormatPart::Timestamp);
                remaining = stripped;
            } else if let Some(stripped) = rest.strip_prefix("{message}") {
                parts.push(FormatPart::Message);
                remaining = stripped;
            } else {
                parts.push(FormatPart::Literal("{".to_string()));
                remaining = &rest[1..];
            }
        }

        if !remaining.is_empty() {
            parts.push(FormatPart::Literal(remaining.to_string()));
        }
        parts
    }

    /// output the log message to the configured outputs
    async fn output_log_aysnc(&mut self, log_info: &LogInfo) {
        let level_str = if self.use_color_output {
            log_info.level.as_colored_string()
        } else {
            log_info.level.as_str().to_string()
        };
        let timestamp = self.get_timestamp(log_info);
        let capacity = timestamp.len() + log_info.message.len() + level_str.len() + self.log_format.len() + 1;

        let mut output = String::with_capacity(capacity);

        for part in &self.format_parts {
            match part {
                FormatPart::Literal(s) => output.push_str(s),
                FormatPart::Level => output.push_str(&level_str),
                FormatPart::Timestamp => output.push_str(&timestamp),
                FormatPart::Message => output.push_str(&log_info.message),
            }
        }
        output.push('\n');

        let bytes = output.as_bytes();
        if log_info.level == LogLevel::Error {
            _ = self.stderr.write_all(bytes).await;
        } else {
            _ = self.stdout.write_all(bytes).await;
        }
    }
}
