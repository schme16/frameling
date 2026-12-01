//! Folding the menu bar when it has less room than its menus need (`src/ui/menuFold.ts`). The menus that don't fit move into a More
//! menu at the end, so nothing runs off the edge. Held to `goldens/shell/menu-bits.json`.

/// How many of the leading menus to show. `widths` are the menus' own widths in order, `room` is the space the bar may use,
/// `more_width` the More button's width and `gap` the space between buttons. All of them when they fit as they are; otherwise as many
/// as fit beside the More button (at least none: the More button alone always shows).
pub fn menus_that_fit(widths: &[f64], room: f64, more_width: f64, gap: f64) -> usize {
    let total: f64 = widths.iter().sum::<f64>() + gap * (widths.len().saturating_sub(1)) as f64;
    if total <= room {
        return widths.len();
    }
    let mut used = more_width;
    let mut shown = 0;
    for w in widths {
        if used + gap + w > room {
            break;
        }
        used += gap + w;
        shown += 1;
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fold_is_todays() {
        let g: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/shell/menu-bits.json")).unwrap()).unwrap();
        let cases = g["fit"].as_array().unwrap();
        for c in cases {
            let widths: Vec<f64> = c["widths"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let out = menus_that_fit(&widths, c["room"].as_f64().unwrap(), c["more"].as_f64().unwrap(), c["gap"].as_f64().unwrap());
            assert_eq!(out as u64, c["out"].as_u64().unwrap(), "{c}");
        }
        assert_eq!(cases.len(), 1500);
    }
}
