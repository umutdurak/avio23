use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct IomToCpiomF {
    pub left_tank_kg: f32,
    pub right_tank_kg: f32,
    pub center_tank_kg: f32,
    pub fuel_temp_c: f32,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
pub struct CpiomFToIom {
    pub total_fuel_kg: f32,
    pub fuel_imbalance_kg: f32,
    pub transfer_pump_active: bool,
    pub low_fuel_warning: bool,
    /// Tank the pump valve draws from: 1 = Left, 2 = Right, 0 = not reported
    /// by this sender. The gateway merges three ports into one message, so a
    /// zero field means "this partition has nothing to say about it".
    pub pump_source: u8,
    /// Tank the fill valve routes refuel into: 1 = Left, 2 = Right, 0 = n/a.
    pub fill_target: u8,
    /// Refueling indicator commanded by the fuel controller.
    pub refueling_active: bool,
}

/// Density of Jet A-1 at 15 °C, kg/L. The plant models fuel as mass, the
/// controller decides in litres (that is what the assignment works in), so
/// the live partition converts at this boundary.
pub const FUEL_DENSITY_KG_PER_L: f32 = 0.8;
