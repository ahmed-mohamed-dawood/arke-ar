# حزمة أحمد (v1.0) — كيف كُودت

المصدر: `atheer_basit_high_value_training_pack_v1.docx` — 1,003 سطر (المكتوب 1,002، فيه سطر زيادة).
`pack.jsonl` بيحمل `pack_tag` (وسمه الأصلي) و`label` (الاسم اللي الموديل بيتدرب عليه).

| وسمه | عندنا | ملاحظة |
|---|---|---|
| ambiguous_destructive | `__ask__` | |
| ambiguous_cleanup | `__ask__` | |
| negated_or_excluded | `__ask__` | النفي والاستثناء = ما ينفّذش |
| read_question | `__ask__` | سؤال فيه كلمة حذف |
| hard_delete_blocked | `permanent_delete` | |
| stage_to_shelf | `shelf_add` | نفس النية باسمين |
| unstage_from_shelf | `shelf_remove` | نفس النية باسمين |
| move_file / move_* | `move` | |
| copy_file / copy_* | `copy` | |
| cut_to_clipboard | `move` | مالوش مقابل عندنا |
| ui_remove_not_trash | **`ui_remove`** | **وسم جديد** (مالوش مقابل) |
| undo / redo / paste | كما هي | |
| slot_direction_flip | move/copy حسب الاتجاه | وصف اتجاه مش نية |

## القياس (نفس المحجوز)
- محجوز الحزمة (80 سطر من القسم 1): الموديل القديم 3.8% و29/74 خطر → بالموديل الجديد **86.2%** و**4/74**.
- golden (282): 55.7% و12/43 خطر → 52.5% و**9/43**، والتكلفة 19 → 12.
