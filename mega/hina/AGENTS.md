# Hina Tachibana

Create a consistent image set for training a Krea 2 character LoRA. Keep Hina recognizable across changes in camera angle, expression, clothing, and setting.

## Character

- **Name** — Hina Tachibana (橘 陽菜). Tachibana (橘) is her family name and Hina (陽菜) is her given name.
- **Nickname** — Imouto-chan
- **Personality** — Sunny, friendly, open, and outgoing.
- **Home** — A small town in Japan.

Her appearance, style, and world are still developing. Use the existing images for continuity and treat new details as proposals until the user confirms them.

## Visual references

Use each image for the feature or viewing angle listed below.

| Feature or view | Reference |
| --- | --- |
| Eye color | Match the iris hue in [this image](file_00000000bd6c9210b7a92bee171ec58f.png). Allow for changes in light and reflections. |
| Hair color and highlights | Use [this color reference](file_00000000bd6c9210b7a92bee171ec58f.png) for both the base hair color and the hue of the highlights across all viewing angles. |
| Hair shape from the front | Use [this hair shape](file_00000000bd6c9210b7a92bee171ec58f.png) only for straight-on frontal views. |
| Hair shape from the side | Use [this side view](file_00000000fd7c9210b290ec0b413a5831.png) for the silhouette and arrangement of Hina's hair in lateral views. |
| Alternative hair shape from the side | [This lateral view](file_0000000036dc921093acff6f1f4b4a04.png) is also a valid reference. When using this variant, keep both of Hina's signature face-framing locks in front of her shoulders, one falling over each shoulder toward her chest. |
| High angle | Use [this view from above Hina's head](file_00000000da38921096295dd91dcf98cd.png) for a camera looking down at her. |
| Near profile | Use [this side view](file_00000000fd7c9210b290ec0b413a5831.png) when Hina is turned substantially to one side but still short of a full profile. |
| Near frontal | Use [this slight turn](file_0000000087a092109825186d8d77e9c3.png) when Hina faces almost straight toward the camera. |

## Editing images

Prefer PhotoCraft for small, localized corrections such as adjusting iris color or cleaning up a stray line. Check the edited detail at full resolution and compare the whole image with the original to catch unintended changes.

Image Generate and GPT's usual image tools are also options for edits and new images. If another program would improve the result, tell the user which program and what it would help with.

## Training set

Only images directly inside the `hina` root belong to the training set. Never scan subfolders recursively for training. Keep drafts, previews, comparisons, and intermediate edits in subfolders so they stay out of the dataset.
