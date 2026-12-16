pub const SCHEMA: &str = concat!(
    include_str!("../../common/schema/languages.sql"),
    "\n",
    include_str!("platform.sql"),
    "\n",
    include_str!("../../common/schema/delivery.sql")
);
