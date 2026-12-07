//! 适用于 Bevy 的层级 GameplayTag 模块。
//!
//! 本 crate 受到 Unreal Engine Gameplay Tags 启发，为 Bevy ECS 提供：
//! - 4 字节紧凑 [`GameplayTag`] 句柄（基于 `NonZeroU32` 空位优化）
//! - World 作用域的 [`GameplayTagRegistry`]（无全局静态单例，天然支持多 World 与并行测试隔离）
//! - 预展开隐式父标签的 [`GameplayTagContainer`]（只读层级查询无需借用注册表）
//! - 支持有效差值夹紧与 RAII 批量事务 [`TagCountBatch`] 的 [`GameplayTagCountContainer`]
//! - 代数布尔表达式查询 [`GameplayTagQuery`] 与标准化条件校验 [`GameplayTagRequirements`]
//! - 双事件通道：即时同步 `EntityEvent`（[`GameplayTagCountChanged`] / [`GameplayTagAdded`] / [`GameplayTagRemoved`]）与缓冲 [`GameplayTagChangeMessage`]
//! - 声明式强类型标签宏 [`define_gameplay_tags!`] 与可选 JSON 加载器

mod container;
mod count_container;
mod ecs;
mod loader;
mod macros;
mod query;
mod registry;
mod requirements;
mod tag;

use bevy_app::{App, Plugin};

pub use container::GameplayTagContainer;
pub use count_container::{GameplayTagCountContainer, TagCountBatch, TagCountChange};
pub use ecs::{
    GameplayTagAdded, GameplayTagAppExt, GameplayTagChangeMessage, GameplayTagCountChanged,
    GameplayTagEntityCommandsExt, GameplayTagRemoved, GameplayTags, apply_entity_tag_changes,
    clear_entity_gameplay_tags, dispatch_tag_changes, notify_entity_tag_stack_change,
    set_entity_tag_count, update_entity_tag_count, update_entity_tag_counts,
};
pub use loader::{GameplayTagTableRow, TagTableLoadError};
pub use query::{GameplayTagQuery, GameplayTagQueryExpr, TagQueryReplaceError};
pub use registry::{GameplayTagRegistry, TagNode};
pub use requirements::GameplayTagRequirements;
pub use tag::{GameplayTag, GameplayTagName, TagRegisterError, TagResolveError};

#[doc(hidden)]
pub mod __private {
    pub use bevy_ecs::{
        resource::Resource,
        world::{FromWorld, World},
    };
}

/// 常用的 GameplayTag 类型、Trait 与宏。
pub mod prelude {
    pub use crate::{
        GameplayTag, GameplayTagAdded, GameplayTagAppExt, GameplayTagChangeMessage,
        GameplayTagContainer, GameplayTagCountChanged, GameplayTagCountContainer,
        GameplayTagEntityCommandsExt, GameplayTagName, GameplayTagPlugin, GameplayTagQuery,
        GameplayTagQueryExpr, GameplayTagRegistry, GameplayTagRemoved, GameplayTagRequirements,
        GameplayTagTableRow, GameplayTags, TagCountBatch, TagCountChange, define_gameplay_tags,
    };
}

/// GameplayTag 模块的插件入口。
///
/// 初始化 [`GameplayTagRegistry`]，注册 [`GameplayTagChangeMessage`]，并在启用
/// `reflect` 特性时注册反射元数据。
///
/// ```
/// use bevy_app::App;
/// use bevy_gameplay_tag::{GameplayTagPlugin, GameplayTagRegistry};
///
/// let mut app = App::new();
/// app.add_plugins(GameplayTagPlugin);
/// assert!(app.is_plugin_added::<GameplayTagPlugin>());
/// assert!(app.world().contains_resource::<GameplayTagRegistry>());
/// ```
#[derive(Default)]
pub struct GameplayTagPlugin;

impl Plugin for GameplayTagPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameplayTagRegistry>()
            .add_message::<GameplayTagChangeMessage>();

        #[cfg(feature = "reflect")]
        {
            app.register_type::<GameplayTag>()
                .register_type::<GameplayTagName>()
                .register_type::<GameplayTagTableRow>()
                .register_type::<GameplayTagContainer>()
                .register_type::<GameplayTagQueryExpr>()
                .register_type::<GameplayTagQuery>()
                .register_type::<GameplayTagRequirements>()
                .register_type::<TagCountChange>()
                .register_type::<GameplayTagCountContainer>()
                .register_type::<GameplayTags>()
                .register_type::<GameplayTagCountChanged>()
                .register_type::<GameplayTagAdded>()
                .register_type::<GameplayTagRemoved>()
                .register_type::<GameplayTagChangeMessage>();
        }
    }
}
