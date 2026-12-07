//! 用于将强类型 GameplayTag 集合定义为 Bevy `Resource` 的声明宏。

/// 定义一个强类型的 [`bevy_ecs::resource::Resource`] 结构体，其字段均为已注册的
/// [`crate::GameplayTag`] 句柄。
///
/// 生成的结构体会自动实现 [`bevy_ecs::world::FromWorld`]，通过
/// `app.init_resource::<MyTags>()` 或 `MyTags::register(&mut registry)` 初始化时，
/// 会将所有声明的标签注册到 [`crate::GameplayTagRegistry`]。
///
/// # 示例
///
/// ```
/// use bevy_app::App;
/// use bevy_gameplay_tag::prelude::*;
///
/// define_gameplay_tags! {
///     /// 在玩法系统中使用的战斗与状态标签。
///     pub struct CombatTags {
///         pub status: "Status",
///         pub status_burning: "Status.Burning" => "Takes fire damage over time",
///         pub status_freeze: "Status.Freeze",
///     }
/// }
///
/// let mut app = App::new();
/// app.add_plugins(GameplayTagPlugin)
///    .init_resource::<CombatTags>();
///
/// let tags = app.world().resource::<CombatTags>();
/// let registry = app.world().resource::<GameplayTagRegistry>();
/// assert!(registry.matches_tag(tags.status_burning, tags.status));
/// assert_eq!(registry.description(tags.status_burning), Some("Takes fire damage over time"));
/// ```
#[macro_export]
macro_rules! define_gameplay_tags {
    (
        $(#[$struct_meta:meta])*
        $vis:vis struct $name:ident {
            $(
                $(#[$field_meta:meta])*
                $field_vis:vis $field:ident : $tag_name:literal $(=> $tag_desc:literal)?
            ),* $(,)?
        }
    ) => {
        $(#[$struct_meta])*
        #[derive($crate::__private::Resource, Clone, Copy, Debug, PartialEq, Eq)]
        $vis struct $name {
            $(
                $(#[$field_meta])*
                $field_vis $field: $crate::GameplayTag,
            )*
        }

        impl $name {
            /// 该标签集合中声明的所有标签名称字面量。
            pub const TAG_NAMES: &'static [&'static str] = &[$($tag_name),*];

            /// 将所有声明的标签注册到 `registry` 中，并返回填充好的标签集合。
            ///
            /// # Panics
            /// 若任意声明的标签名称字面量无效则会 panic。
            pub fn register(registry: &mut $crate::GameplayTagRegistry) -> Self {
                Self {
                    $(
                        $field: $crate::__define_gameplay_tags_register_one!(
                            registry,
                            $tag_name $(=> $tag_desc)?
                        ),
                    )*
                }
            }
        }

        impl $crate::__private::FromWorld for $name {
            fn from_world(world: &mut $crate::__private::World) -> Self {
                let mut registry = world.get_resource_or_init::<$crate::GameplayTagRegistry>();
                Self::register(&mut registry)
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __define_gameplay_tags_register_one {
    ($registry:expr, $tag_name:literal => $tag_desc:literal) => {
        $registry
            .register_with_desc($tag_name, $tag_desc)
            .unwrap_or_else(|err| panic!("Invalid GameplayTag literal '{}': {err}", $tag_name))
    };
    ($registry:expr, $tag_name:literal) => {
        $registry
            .register($tag_name)
            .unwrap_or_else(|err| panic!("Invalid GameplayTag literal '{}': {err}", $tag_name))
    };
}
