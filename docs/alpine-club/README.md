# Alpine Club

The visual direction for **Fanatec Test Drive** takes its colours from a mountain sunset and its shapes from vintage rally plates and analogue instruments. These 1920 × 1080 mock-ups show how the same design carries from the title screen to a timed lap.

![Alpine Club title screen with a winding road, layered mountain silhouettes and a low gold sun](title.png)

## Colour palette

![Four primary colours and five supporting colours with their sRGB hex values](palette.svg)

| Colour | sRGB | Where to use it |
| --- | --- | --- |
| Pine | `#102932` | Garage background, instrument faces and text on cream or gold |
| Cream | `#FFF4D9` | Title sky, setup sheet, dial markings and primary text on pine |
| Gold | `#FFB627` | Start button, selected tab, lap and gear badges, needle and map marker |
| Vermilion | `#EE4932` | Redline, winding road and the paired stripes on the wordmark and garage |
| Parchment | `#F9E9C5` | Course heading behind the circuit name and map |
| Ochre, rust and spruce | `#E8983C`, `#AC4932`, `#30606A` | Mountain ranges, from the distant peaks to the nearest ridge |
| Mint | `#74F9B5` | Time gained against the best lap. Keep the minus sign visible. |

## Lettering and illustration

Use the [light-background wordmark](../wordmark-light.svg) on cream and the [dark-background wordmark](../wordmark-dark.svg) on pine. Both SVGs include the mountain badge, Fanatec lettering and custom slab-serif **TEST DRIVE** lettering as paths.

Use the [round badge](badge.svg) for square icons. The [README banner](../banner.svg) pairs the cream wordmark with the mountain pass. Keep the full 1600 × 350 composition when resizing it.

The road in the badge continues into the title illustration. Use flat areas of colour, overlapping ridges and a dark foreground of firs. Leave clear sky around the wordmark.

| Typeface | Reference size at 1080p | Use |
| --- | --- | --- |
| Lato Black | 79 px speed, 65 px gear, 59 px course, 52 px timer | Large numbers and headings |
| Barlow Semi Condensed SemiBold | 24 px settings, 20 px tabs, 19 px keys | Labels, controls and supporting text |

The game ships both fonts in `assets/alpine/`. The shared UI colours and font paths live in `src/visual/club.rs`.

## Garage

Keep the car in view on the right. Group the course map and settings on one cream sheet, with the gold **Start Drive** button underneath. Use round paint swatches and outline the selected colour in gold. The paired stripes separate the course from its settings and frame the edge of the garage.

![Drive setup with the cream settings sheet, car preview and round paint swatches](garage.jpg)

## Driving HUD

Keep the road ahead clear. The lap timer sits at the upper left, force feedback at the upper right, the course map at the lower left and the rev counter at the lower right.

| [Starting grid](grid.jpg) | [Timed lap](lap.jpg) |
| --- | --- |
| ![First lap with stationary controls and the dial at idle](grid.jpg) | ![Moving car with best time, signed delta and highlighted route](lap.jpg) |

- Keep the timer and speed readout plain. Leave the space after the lap time and below **KM/H** clear.
- Use a cream scale and gold needle on a pine dial. Keep the tick marks visible over the gold and vermilion bands at the high end of the scale.
- Place the gold gear indicator on the lower-left edge of the dial. Keep speed and gear readable at a glance.
- Show the best time and signed delta below the clock when available. Keep stationary shortcuts out of the moving view.

## Trackside signs

![Alpine gantry, fence boards, chevrons, pit lane and circuit operations signs](trackside.png)

The start/finish gantry frames the Alpine badge and cream lettering with the same mountain colours as the title screen. Repeat the badge on pine at the fence and pit garages. Use pine on gold for the **Test Drive** boards and turn chevrons. Keep the chevrons and direction arrows free of lettering so the game can mirror them for left turns.

The eight signs share `art/circuit.svg`. Keep the four 256 px rows aligned with the crops in `src/circuit_art/paddock.rs`. With Lato Black installed, export the sheet from the project root using Inkscape and KTX-Software 4.4.2.

```sh
inkscape art/circuit.svg -o docs/alpine-club/trackside.png
ktx create --format R8G8B8A8_SRGB --assign-tf srgb --generate-mipmap --zstd 12 \
    docs/alpine-club/trackside.png assets/alpine/circuit.ktx2
ktx validate assets/alpine/circuit.ktx2
```

## Game artwork

The editable title, dial, needle and steering wheel are in `art/alpine-club/`. The game draws the current course, start button, speed, gear and rotating needle separately. Keep the centre of the needle aligned with the dial pivot at (208, 166) on its 376 × 336 canvas.

To refresh the textures from the project root, install the bundled fonts locally so Inkscape can find them, then run

```sh
for name in title dial needle wheel; do
    inkscape "art/alpine-club/$name.svg" -o "assets/alpine/$name.png"
done
inkscape docs/wordmark-dark.svg -w 1320 -o assets/alpine/wordmark.png
```

Update the matching entries in `assets/SHA256SUMS` when shipping new textures.
