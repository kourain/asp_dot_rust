mod log_level;
mod logger;
mod loginfo;

pub use log_level::LogLevel;
pub use logger::Logger;
pub use loginfo::{LogCommand, LogInfo};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

type LogSender = broadcast::Sender<LogCommand>;
pub type LogReceiver = broadcast::Receiver<LogCommand>;
static LOG_CHANNEL_CAPACITY: AtomicU64 = AtomicU64::new(4096);

static LOG_SENDER: OnceLock<LogSender> = OnceLock::new();
static LOG_RUNNING: AtomicBool = AtomicBool::new(true);
static DEFAULT_LOG_ENABLE: AtomicBool = AtomicBool::new(true);
static DEFAULT_LOG_RUNNING: AtomicBool = AtomicBool::new(false);

/// Writes the log commands to the console, in a background task.
struct ConsoleTask {
    receiver: LogReceiver,
    logger: Logger,
    /// The entry that is being written.
    current: Option<LogInfo>,
}

impl ConsoleTask {
    async fn run(mut self) {
        loop {
            let received = self.receiver.recv().await;
            if !DEFAULT_LOG_ENABLE.load(Ordering::Relaxed) {
                return;
            }
            self.current = match received {
                Ok(command) => self.apply(command),
                Err(RecvError::Lagged(missed)) => Some(Self::missed_entries(missed)),
                Err(RecvError::Closed) => return,
            };
            // Tokio refuses to write as soon as the runtime begins to shut down.
            if let Some(entry) = &self.current
                && self.logger.try_write_log(entry).await.is_err()
            {
                self.logger.write_log_blocking(entry);
            }
            self.current = None;
        }
    }

    /// Changes the settings of the console, or returns the entry to write.
    fn apply(&mut self, command: LogCommand) -> Option<LogInfo> {
        match command {
            LogCommand::Log(entry) => return Some(entry),
            LogCommand::SetLogFormat(format) => self.logger.set_log_format(format),
            LogCommand::SetTimeFormat(format) => self.logger.set_date_time_format(format),
            LogCommand::SetLogLevel(level) => self.logger.set_level(level),
            LogCommand::SetEnable(_) => {}
            LogCommand::SetDefaultLogger(enable) => DEFAULT_LOG_ENABLE.store(enable, Ordering::Release),
            LogCommand::SetUseColorOutput(enable) => self.logger.set_use_color_output(enable),
        }
        None
    }

    fn missed_entries(count: u64) -> LogInfo {
        LogInfo {
            timestamp: time::UtcDateTime::now(),
            level: LogLevel::Error,
            message: format!("LOGGER Missed {count} log messages due to lag"),
        }
    }
}

impl Drop for ConsoleTask {
    /// A runtime drops its tasks when it shuts down, also after a panic in `main`. Write what is still queued.
    fn drop(&mut self) {
        let mut entry = self.current.take();
        while DEFAULT_LOG_ENABLE.load(Ordering::Relaxed) {
            if let Some(entry) = entry.take() {
                self.logger.write_log_blocking(&entry);
            }
            entry = match self.receiver.try_recv() {
                Ok(command) => self.apply(command),
                Err(TryRecvError::Lagged(missed)) => Some(Self::missed_entries(missed)),
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            };
        }
        DEFAULT_LOG_RUNNING.store(false, Ordering::Release);
    }
}

pub struct LOGGER;
impl LOGGER {
    /// Log a message (non-blocking, sends through channel)
    pub fn log(level: LogLevel, message: impl Into<String>) {
        let sender = Self::get_sender();
        if LOG_RUNNING.load(Ordering::Relaxed) {
            let log_info = LogInfo {
                timestamp: time::UtcDateTime::now(),
                level,
                message: message.into(),
            };

            _ = sender.send(LogCommand::Log(log_info));
        }
    }

    /// Returns whether log publishing is enabled process-wide.
    pub fn is_running() -> bool {
        LOG_RUNNING.load(Ordering::Relaxed)
    }

    /// Sets the console output format, for example `"[{level}] {timestamp} {message}"`.
    pub fn with_format(format: impl Into<String>) {
        _ = Self::get_sender().send(LogCommand::SetLogFormat(format.into()));
    }

    /// Sets the UTC timestamp format using strftime directives, e.g. `%Y-%m-%d %H:%M:%S%.3f`.
    /// An invalid format leaves the current format in effect.
    pub fn with_time_format(format: impl Into<String>) {
        _ = Self::get_sender().send(LogCommand::SetTimeFormat(format.into()));
    }

    /// set whether to use colored output
    pub fn with_color_output(true_or_false: bool) {
        _ = Self::get_sender().send(LogCommand::SetUseColorOutput(true_or_false));
    }

    /// set the log level
    pub fn with_level(level: LogLevel) {
        _ = Self::get_sender().send(LogCommand::SetLogLevel(level));
    }

    /// Enable logger
    pub fn enable() {
        LOG_RUNNING.store(true, Ordering::Release);
        _ = Self::get_sender().send(LogCommand::SetEnable(true));
    }

    /// Disable logger
    pub fn disable() {
        LOG_RUNNING.store(false, Ordering::Release);
        _ = Self::get_sender().send(LogCommand::SetEnable(false));
    }

    pub fn trace(message: impl Into<String>) {
        Self::log(LogLevel::Trace, message);
    }

    pub fn debug(message: impl Into<String>) {
        Self::log(LogLevel::Debug, message);
    }

    pub fn info(message: impl Into<String>) {
        Self::log(LogLevel::Info, message);
    }

    pub fn warn(message: impl Into<String>) {
        Self::log(LogLevel::Warn, message);
    }

    pub fn error(message: impl Into<String>) {
        Self::log(LogLevel::Error, message);
    }

    pub fn verbose(message: impl Into<String>) {
        Self::log(LogLevel::Verbose, message);
    }

    fn get_sender() -> &'static LogSender {
        let sender = LOG_SENDER.get_or_init(|| {
            if DEFAULT_LOG_ENABLE.load(Ordering::Relaxed) && tokio::runtime::Handle::try_current().is_err() {
                eprintln!("LOGGER warning: default logger was not started because no tokio runtime is running");
            }
            broadcast::channel(LOG_CHANNEL_CAPACITY.load(Ordering::Relaxed) as usize).0
        });
        Self::start_default_logger(sender);
        sender
    }

    /// spawn a log receiver for a specific task
    pub fn spawn_log_receiver() -> LogReceiver {
        Self::get_sender().subscribe()
    }

    /// start the default logger in a background task
    pub fn enable_default_logger() {
        Self::use_default_logger(true);
    }

    /// disable the default logger
    pub fn disable_default_logger() {
        Self::use_default_logger(false);
    }

    /// set the capacity of the log channel, you must call this at top of main() before any logging occurs
    /// ```no_run
    /// use asp_dot_rust::logging::LOGGER;
    /// use asp_dot_rust::Application;
    /// #[tokio::main]
    /// async fn main() {
    ///   LOGGER::set_logger_capacity(4096);
    ///   Application::new("").build().run().await;
    /// }
    /// ```
    pub fn set_logger_capacity(capacity: u64) {
        // The broadcast channel panics when its capacity is zero.
        LOG_CHANNEL_CAPACITY.store(capacity.max(1), Ordering::Release);
    }

    fn use_default_logger(true_or_false: bool) {
        if true_or_false {
            DEFAULT_LOG_ENABLE.store(true, Ordering::Release);
            Self::get_sender();
        } else {
            DEFAULT_LOG_ENABLE.store(false, Ordering::Release);
        }
    }
    fn start_default_logger(sender: &LogSender) {
        if !DEFAULT_LOG_ENABLE.load(Ordering::Relaxed) || DEFAULT_LOG_RUNNING.load(Ordering::Acquire) {
            return;
        }
        if let Ok(handler) = tokio::runtime::Handle::try_current() {
            let receiver = sender.subscribe();
            if DEFAULT_LOG_RUNNING.swap(true, Ordering::AcqRel) {
                return;
            }
            handler.spawn(ConsoleTask { receiver, logger: Logger::new(), current: None }.run());
        }
    }
}
