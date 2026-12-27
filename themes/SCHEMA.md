# ملف ثيمات أثير — `atheer.theme/1`

**المسار المقترح في الريبو:** `themes/atheer-themes.json` (جذر الريبو، عشان الموقع يقرا منه raw).
**الملف:** `atheer-themes.json` — ٣٠ ثيم، ٤٨ ك.ب، UTF-8.
**المولّد:** `gen.py` (بايثون ستاندرد لايبراري، بيولّد نفس الملف بالظبط — القيم محسوبة مش مكتوبة باليد).

## الشكل

```json
{ "version": 1, "generated_at": "...", "blend": {...}, "themes": [ ... ] }
```

- `version`: ١ (نسخة الملف).
- `generated_at`: وقت التوليد.
- `themes`: مصفوفة واحدة، كل الثيمات جواها.
- `blend`: **إضافة مني** (مش في schema الموقع) — قاعدة الدمج الحر، موصوفة تحت. لو الموقع مش عايزها، يتجاهلها.

## حقول الثيم (نفس أسماء الـschema اللي بعتها وكيل الموقع)

| حقل | نوع | ملاحظة |
|---|---|---|
| `schema` | string | `"atheer.theme/1"` |
| `id` | string | فريد، `kebab-case`، ثابت (مينفعش يتغيّر بعد النشر) |
| `name` / `name_ar` | string | الاسم بالإنجليزي والعربي |
| `version` | string | نسخة الثيم |
| `author` / `license` | string | `Atheer Studio` / `MIT` |
| `mode` | `"light"` \| `"dark"` | بيحكم ألوان النظام اللي الثيم بيوصفها |
| `targets` | array | `["dock"]` / `["explorer"]` / `["explorer","dock"]` |
| `tags` | array<string> | عربي، للبحث والفلترة |
| `colors.bg` `surface` `surface_alt` `chrome` `text` `text_muted` `accent` `accent_text` `success` `warning` `danger` | `#RRGGBB` | |
| `colors.border` | `rgba(r,g,b,a)` | |
| `material.type` | `solid` \| `mica` \| `acrylic` | |
| `material.blur` | number | ٠ دايمًا دلوقتي (البليزر بيتحدد من نوع الخامة) |
| `material.opacity` | 0..1 | |
| `shape.window_radius` `shape.item_radius` | number (px) | |
| `shape.density` | `compact` \| `normal` \| `comfortable` | |
| `explorer.layout` | `list` \| `grid` | |
| `explorer.sidebar_width` `row_height` | number (px) | |
| `explorer.show_statusbar` | bool | |
| `dock.shape` | `attached` \| `floating` | |
| `dock.icon_size` `gap` | number (px) | |
| `dock.labels` | bool | |
| `dock.position` | `bottom` \| `left` \| `right` | |
| `motion.speed` | `slow` \| `normal` \| `fast` | |
| `motion.reduce` | bool | |
| `preview.image` `preview.thumb` | string | **فاضية** دايمًا (الموقع يولّد المعاينة) |

## إضافاتي على الـschema (٣ حاجات، كلها اختيارية للموقع)

1. **`icons`** (مطلوب في كل ثيم في الملف ده):
   ```json
   "icons": { "pack": "papirus", "variant": "dark" }
   ```
   - `pack`: `atheer` (الأصلية، الافتراضي لو الحقل مش موجود) \| `papirus` \| `ico-portal` (محجوزة، مش مدمجة بعد).
   - `variant`: `default` \| `light` \| `dark` — بس لحزم ليها variants (`papirus`). بيتشال خالص لحزمة `atheer`.
2. **`dock.glass_radius`** (number، افتراضي ٢٤) — استدارة زجاج الدوك. في البرنامج ده إعداد `dock_radius`.
3. **`dock.magnify`** (number، نسبة مئوية، افتراضي ١٠٠) — تكبير الأيقونة تحت المؤشر. في البرنامج `dock_magnify` (٠ = دوك ساكن).

## قاعدة الدمج الحر (`blend`)

```json
"blend": {
  "rule": "a mixed theme takes colors from one theme and shape/material/icons from another; every value is copied, nothing is recomputed",
  "sources": ["colors","material","shape","explorer","dock","motion","icons"],
  "derived": {
    "text_muted": "mix(surface, text, 0.72)",
    "surface_alt": "mix(surface, text, 0.07) in dark, mix(surface, text, 0.06) in light",
    "chrome": "surface_alt",
    "border": "rgba(text, 0.14) in dark, rgba(text, 0.12) in light",
    "accent_text": "whichever of #ffffff and #12100f has more contrast on accent"
  },
  "id": "atheer-mix-<colors-id>-<shape-id>"
}
```
- `mix(a, b, t)` = خلط خطّي في sRGB لكل قناة: `a + (b - a) * t`، مقرّب لأقرب عدد صحيح.
- الدمج بياخد مجموعات كاملة (مش قيم فردية): الألوان من ثيم، والشكل من ثيم، والأيقونات من ثيم.
- `derived` = إزاي القيم المشتقة بتتحسب لو حد بنى ثيم جديد بإيده. البرنامج بيحسبها بنفس المعادلات، فاللي في الملف واللي في البرنامج واحد.

## بوابات التباين (كل الـ٣٠ بيعدّوها)

كل ثيم اتفحص وقت التوليد (WCAG 2.1، sRGB):
- `text` على `surface` ≥ **7:1**
- `text_muted` على `surface` ≥ **4.5:1**
- `accent_text` على `accent` ≥ **4.5:1**
- `accent` على `surface` ≥ **3:1** (خطوط وأيقونات)

`gen.py` بيرفض يولّد أي ثيم بيفشل في واحدة منهم.

## التوزيع

- ١٠ `targets:["dock"]` — دوك.
- ١٠ `targets:["explorer"]` — إكسبلورر.
- ١٠ `targets:["explorer","dock"]` — مدمج.
- الأيقونات: ٢٤ `papirus`، ٤ `atheer`، ٢ `ico-portal` (دليل على المستقبل).
