//! The issued polo, denim trousers and shoes do not overlap on any
//! simulated body part. Keep the full BloodLocation count for absorption:
//! the polo covers Back too, even though Back has no separate thermal node.
use super::*;

fn covering(part: usize, worn: u8) -> Option<usize> {
    let index = match part {
        4..=7 => 0,
        10..=14 => 1,
        15..=16 => 2,
        _ => return None,
    };
    (worn & (1 << index) != 0).then_some(index)
}
fn true_insulation(value: f32) -> f32 {
    2. * value + 0.5 * value.powi(3)
}
fn true_wind(value: f32) -> f32 {
    value + 0.5 * value.powi(2)
}
fn layer_protection(node: &mut [f32; 9], kit: &starter::Garments, layer: Option<usize>) {
    if let Some(i) = layer {
        let wet = (kit.wet[i] * 0.01).clamp(0., 1.);
        let fabric = &starter::Garments::LAYERS[i];
        node[5] = 0.05 + true_insulation(fabric.insulation) * (1. - 0.75 * wet);
        node[6] = 0.05 + true_wind(fabric.wind) * (1. - 0.45 * wet);
        node[8] = wet;
    } else {
        node[5] = 0.;
        node[6] = 0.;
        node[8] = 0.;
    }
}

impl Model {
    pub(super) fn moisture(
        &mut self,
        air: Air,
        kit: &mut starter::Garments,
        prior: f32,
        multiplier: f32,
        seconds: f32,
    ) -> f32 {
        let increase = multiplier * 0.015;
        let decrease = multiplier * 0.01;
        let rain = if air.rain >= 0.1 { air.rain } else { 0. };
        // Drizzle suppresses exterior drying without adding measurable rain.
        let outer = if air.rain > 0. {
            rain * increase
        } else {
            -(0.1 + (air.ambient - 5.).max(0.) / 10.) * decrease
        };
        let sweat_transfer = 0.4 + 0.6 * ((air.ambient + 10.) / 20.).clamp(0., 1.);
        let mut skin = [prior; PARTS];
        let mut sweating = [false; PARTS];
        let mut through = [false; PARTS];
        for (i, wet) in kit.wet.iter_mut().enumerate() {
            // A loose garment is in the authenticated player's inventory.
            // Integrate its hourly drying rate only for live game seconds.
            if air.worn & (1 << i) == 0 {
                *wet = (*wet - seconds * (20. / 3600.)).max(0.);
            }
        }
        // First pass goes from the skin to the garment. The garment-wide
        // wetness resulting from all perspiring parts affects the next pass.
        for (i, node) in self.nodes.iter().enumerate() {
            let sweat = node[4].clamp(0., 1.).powi(2) * (1. - 0.8 * DISTANCE[i]);
            let delta = if sweat > 0.1 {
                sweat * increase
            } else if rain == 0. {
                -((node[1] - 20.) / 22.).powi(2) * decrease
            } else {
                0.
            };
            skin[i] = (skin[i] + delta).clamp(0., 100.);
            sweating[i] = delta > 0.;
            if let Some(layer) = covering(i, air.worn) {
                let wet = &mut kit.wet[layer];
                if sweating[i] && skin[i] >= 25. {
                    through[i] = true;
                    *wet = (*wet
                        + delta * sweat_transfer * starter::Garments::LAYERS[layer].absorption)
                        .min(100.);
                } else if delta < 0. && skin[i] <= 50. {
                    *wet = (*wet + delta).max(0.);
                }
            }
        }
        for (i, body) in skin.iter_mut().enumerate() {
            // Protection limits further rain exposure. Raising an
            // umbrella cannot dry an already soaked layer or skin.
            let ceiling = if air.umbrella { 100. * UMBRELLA[i] } else { 100. };
            if let Some(layer) = covering(i, air.worn) {
                let properties = &starter::Garments::LAYERS[layer];
                let wet = &mut kit.wet[layer];
                let transfer = if outer > 0. {
                    if *wet <= ceiling { outer * properties.absorption } else { 0. }
                } else if !through[i] {
                    outer
                } else {
                    0.
                };
                *wet = (*wet + transfer / properties.area).clamp(0., 100.);
                if !sweating[i]
                    && (outer > 0. && *wet >= 50. && *body <= ceiling
                        || outer < 0. && *wet <= 50.)
                {
                    *body = (*body + outer * 0.5).clamp(0., 100.);
                }
            } else if *body <= ceiling || outer < 0. && !sweating[i] {
                *body = (*body + outer).clamp(0., 100.);
            }
        }
        for (i, node) in self.nodes.iter_mut().enumerate() {
            layer_protection(node, kit, covering(i, air.worn));
        }
        let mean = skin.into_iter().sum::<f32>() / PARTS as f32;
        (mean + (prior - mean) * 0.1).clamp(0., 100.)
    }
}
