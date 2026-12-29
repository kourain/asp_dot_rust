use tokio_util::sync::CancellationToken;

use crate::macros::DependencyInjectableService;

/// Tells when the application stops, and stops it, like `IHostApplicationLifetime` in ASP.NET Core.
/// `ApplicationBuilder::build()` registers it. Inject it with `Serv<ApplicationLifetime>`.
#[derive(Default, DependencyInjectableService)]
pub struct ApplicationLifetime {
    #[di(default)]
    stopping: CancellationToken,
    /// Cancelled when the web host has finished its requests, which can depend on the background services.
    #[di(default)]
    pub(crate) web_host_stopped: CancellationToken,
}

impl ApplicationLifetime {
    /// A token that is cancelled when the application begins to stop. `HttpContext::request_aborted` is cancelled
    /// at the same time, and also when the client leaves. Cancelling this token has no effect on the application.
    pub fn stopping(&self) -> CancellationToken {
        self.stopping.child_token()
    }

    /// Begins to stop the application. `Application::run` returns when it has stopped.
    pub fn stop(&self) {
        self.stopping.cancel();
    }
}
