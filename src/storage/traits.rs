use crate::card::Card;
use crate::error::AppError;

/// 卡片存储契约：任何「落库」介质（收件箱 / 归档）都实现它。
///
/// 取代旧 `ZettelStorage`——`Card` 是全仓库唯一根模型（迁移第二步，PRD §7）。
pub trait CardStorage {
    fn save_card(&self, card: &Card) -> Result<(), AppError>;
    fn load_card(&self, id: &str) -> Result<Card, AppError>;
}
