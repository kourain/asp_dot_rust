use super::ApplicationBuilder;

/// Groups actions: `register` maps them with `ApplicationBuilder::map_action`.
pub trait Controller {
    fn register(app: &mut ApplicationBuilder);
}
