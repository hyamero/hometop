use super::*;
use crate::core::jsmath::cos;

fn dune(x: f64, base: f64, amp: f64, per: f64, ph: f64) -> f64 {
    base - amp * sin(x / per + ph) - amp * 0.35 * sin(x / (per * 0.43) + ph * 2.0)
}

const CAMEL: [&[u8; 4]; 3] = [b".#.#", b"###.", b"#.#."];

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let sx = if night {
        x
    } else {
        x + sin(t * 4.0 + y * 1.7) * 0.45
    };
    let far = dune(sx, 9.2, 1.2, 7.0, 1.0);
    let mid = dune(x, 11.5, 1.6, 5.2, 2.4);
    let near = dune(x, 14.0, 1.4, 6.5, 0.3);
    let slope = |per: f64, ph: f64| 0.5 + 0.5 * cos(x / per + ph);
    let mut caravan = false;
    for k in 0..3 {
        let cx = (((t * 0.7 + f64::from(k) * 5.0) % 80.0) - 10.0).floor();
        let top = dune(cx + 1.0, 9.2, 1.2, 7.0, 1.0)
            .min(dune(cx + 1.0, 11.5, 1.6, 5.2, 2.4))
            .ceil()
            - 3.0;
        if x >= cx
            && x < cx + 4.0
            && y >= top
            && y < top + 3.0
            && CAMEL[(y - top) as usize][(x - cx) as usize] == b'#'
        {
            caravan = true;
        }
    }
    if night {
        if caravan {
            return hex("#0b0a12");
        }
        if y >= near {
            return mix("#2a2234", "#191520", slope(6.5, 0.3));
        }
        if y >= mid {
            return mix("#3a3048", "#231d2e", slope(5.2, 2.4));
        }
        if y >= far {
            return mix("#2b2a40", "#22223a", slope(7.0, 1.0));
        }
        let mut col = vgrad(y, "#05060f", "#1d1b33", 1.2);
        let band = (y - 1.0 - (x - 14.0) * (0.28 + 0.06 * sin(t * 0.05))).abs();
        if band < 3.2 {
            col = mix(
                col,
                "#4c4868",
                (1.0 - band / 3.2) * (0.35 + 0.35 * hsh((x / 2.0).floor(), y, 5.0)),
            );
        }
        return stars(x, y, col, far, 11.0, 0.05, t);
    }
    if caravan {
        return hex("#3b2a22");
    }
    if y >= near {
        return mix("#d2a06a", "#9c6a44", slope(6.5, 0.3));
    }
    if y >= mid - 1.5 && y < mid && hsh((x - t * 6.0).floor(), y, 77.0) < 0.05 {
        return mix(vgrad(y, "#5c7b96", "#c2a488", 1.6), "#e8c898", 0.55);
    }
    if y >= mid {
        return mix("#c99a68", "#8e6446", slope(5.2, 2.4));
    }
    if y >= far {
        return mix("#b9977c", "#9a7d6c", slope(7.0, 1.0));
    }
    let col = vgrad(y, "#5c7b96", "#c2a488", 1.6);
    let halo = Halo {
        ink: "#f1e6c8",
        radius: 6.0,
        strength: 0.25,
    };
    disc(x, y, [44.5, 2.5], 1.6, "#f1e6c8", col, halo)
}
