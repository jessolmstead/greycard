# Film reference white balance

When Film is on, a real film stock does not adapt to the scene's light the way a camera's auto white balance does: daylight film (D55) goes warm under tungsten lamps and cool in open shade, while tungsten film (Vision3 200T / 500T, `T`) goes neutral under lamps and blue in daylight.

Issue #1078 adds a live **Film reference** white balance option (`WhiteBalance::FilmReference`) so a raw can be white-balanced to the active film stock's taking light rather than the camera's recorded white.

## Model and sidecar format

`WhiteBalance::FilmReference` is stored as a mode of its own (`"mode": "film_reference"` under `white_balance`), with no temperature or tint numbers alongside it. Because `WhiteMode` already carries `#[serde(other)] Unknown`, older builds read it as `As shot` without rejecting the sidecar.

Storing the mode rather than snapping the sliders to a fixed temperature means switching film stocks — for instance from a daylight stock (`D55`, ~5503 K) to a tungsten cine stock (`T`, ~2813 K) — updates the white balance automatically with no hardcoded table.

## Resolution and fallbacks

`greycard_engine::film::reference_temp_tint` reads `profile.reference_illuminant` from the loaded film pack, computes its CIE 1931 2° chromaticity via `greycard_film::spectra::xy`, and converts `(x, y)` to `(cct, duv)` through `greycard_core::color::xy_to_temp_tint`.

In `stages()`, `WhiteBalance::FilmReference` resolves to `WhitePoint::TempTint(tt)` on color raws when Film is active and the pack has the stock, and falls back to `WhitePoint::AsShot` when:

- Film is switched off, or the film pack / stock is unavailable;
- the input is a non-raw picture or a monochrome sensor frame;
- Negative conversion is active (which always develops the scan at `As shot` and applies white balance on the positive).

## UI behavior

In the Develop tab's White Balance section, the **As shot** toggle, **Film reference** toggle, and **Auto** preset chevron are replaced by a single white balance dropdown beside plain **Auto** and **Neutral** buttons:

- **Menu entries (raw):** **As shot** (default), **Film reference**, a separator, and the six presets (**Daylight**, **Cloudy**, **Shade**, **Tungsten**, **Fluorescent**, **Flash**). On non-raw pictures, only **As shot** is offered.
- **Film reference discoverability and hint:** **Film reference** stays visible in the menu even before Film is enabled, disabled with a context-specific muted hint (**Film is off**, **Negative is on**, **No film data**, or **Film unavailable**). When Film is on and known, it enables with the active film stock's display name as its hint, updating live when the stock changes.
- **Display labels:** The dropdown button shows the active mode (**As shot**, **Film reference**, or the matched preset name). Clicking **Auto** displays **Auto** (ephemeral UI state; no edit schema change). Dragging a slider or using **Neutral** switches to **Custom**, unless the sliders match **As shot**, in which case the edit snaps to `WhiteBalance::AsShot` and displays **As shot**.
- **Dormant `FilmReference`:** Turning Film off, or turning Negative conversion on, falls back visually to **As shot** while preserving `WhiteBalance::FilmReference` in the edit, restoring **Film reference** automatically when Film is re-enabled (and Negative is off) unless the user explicitly selects **As shot** or another white balance while Film is off. The masks' own white balances are taken from the scan's As shot white, as the export takes them.
