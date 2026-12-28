--- a/crates/platform/src/windows/dock/island.rs
+++ b/crates/platform/src/windows/dock/island.rs
@@ -213,6 +213,15 @@ pub fn adopt(hwnd: isize) -> bool {
         return false;
     }
     let ex = ex_style(h);
+    // Said once, in the log, so a question about what this window can be asked for is answered by
+    // the machine rather than by what the API documents. A window with
+    // `WS_EX_NOREDIRECTIONBITMAP` is the case the acrylic is meant for (its pixels are
+    // DirectComposition's), so these two bits are what says which window we are actually on.
+    log::info!(
+        "dock: window styles ex={ex:#010x} no-redirection-bitmap={} layered={}",
+        ex & 0x0020_0000 != 0,
+        ex & 0x0008_0000 != 0
+    );
     let want = island_ex_style(ex);
     if want != ex {
         // Windows only takes a changed TOOLWINDOW / APPWINDOW into account for the taskbar when
@@ -250,6 +259,13 @@ pub fn adopt(hwnd: isize) -> bool {
     );
     dwm_u32(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
     dwm_u32(h, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0 as u32);
+    // After the attributes above, not before: the non-client policy is one of the things a
+    // backdrop is drawn under, and the bar's blur is asked for once, here, for good.
+    let backdrop = super::backdrop::apply(hwnd);
+    log::info!(
+        "dock: backdrop {backdrop:?} (build {}, ex={ex:#010x})",
+        crate::windows::windows_version().map_or(0, |(_, _, build)| build),
+    );
     answer_mouse_activation(h);
     raise(hwnd);
     true
diff --git a/crates/platform/src/windows/dock/system.rs b/crates/platform/src/windows/dock/system.rs
index 9b7396b..e290afc 100644
--- a/crates/platform/src/windows/dock/system.rs
+++ b/crates/platform/src/windows/dock/system.rs
@@ -24,7 +24,7 @@ use crate::dock::layout::Rect;
 
 pub use crate::dock::appbar::Note;
 pub use super::appbar::{events as appbar_events, register, release, reserve};
-pub use super::apps::{activate, aumid, covering, frameless, launch, minimize, running};
+pub use super::apps::{activate, aumid, covering, frameless, launch, minimize, run, running};
 pub use super::hit::set_region;
 pub use super::island::{
     adopt, client as window_client, layout_events, place, raise, rect as window_rect, set_visible,
diff --git a/crates/ui/assets/animations/index.json b/crates/ui/assets/animations/index.json
index 8712ea1..1860a61 100644
--- a/crates/ui/assets/animations/index.json
+++ b/crates/ui/assets/animations/index.json
@@ -47,21 +47,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(0.976) rotate(-0.6deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(6.6px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-1.7999999999999998deg)",
+       "transform": "translateX(0px) translateY(15.4px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(6px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -73,27 +73,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-9.9px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-15.399999999999999px,-8.8px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(6px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-30.799999999999997px,-17.6px) scale(0.97)",
-       "opacity": 0,
-       "filter": "blur(6px)"
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
+       "filter": "blur(0px)"
       }
      ]
     },
@@ -105,19 +99,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.72)",
+       "transform": "translateX(0px) translateY(-17.6px) scale(1)",
        "opacity": 0.55,
-       "filter": "blur(6px)"
+       "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-3.3px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -131,19 +125,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(11px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(24.2px) scale(0.9)",
        "opacity": 0,
        "filter": "blur(6px)"
       }
@@ -157,21 +151,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.96)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(7.7px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(19.8px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(6px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -221,21 +215,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(0.988) rotate(-0.0deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(4.8px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-0.0deg)",
+       "transform": "translateX(0px) translateY(11.2px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(2px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -247,27 +241,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-7.2px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-11.2px,-6.4px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(2px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-22.4px,-12.8px) scale(0.97)",
-       "opacity": 0,
-       "filter": "blur(2px)"
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
+       "filter": "blur(0px)"
       }
      ]
     },
@@ -279,19 +267,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.84)",
+       "transform": "translateX(0px) translateY(-12.8px) scale(1)",
        "opacity": 0.55,
-       "filter": "blur(2px)"
+       "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-2.4px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -305,21 +293,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(8px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(17.6px) scale(0.9)",
        "opacity": 0,
-       "filter": "blur(2px)"
+       "filter": "blur(6px)"
       }
      ]
     },
@@ -331,21 +319,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.97)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(5.6px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(14.4px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(2px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -395,21 +383,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(1.0) rotate(-0.0deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(3px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-0.0deg)",
+       "transform": "translateX(0px) translateY(7px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -421,26 +409,20 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-4.5px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-7.0px,-4.0px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(0px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-14.0px,-8.0px) scale(0.97)",
-       "opacity": 0,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
        "filter": "blur(0px)"
       }
      ]
@@ -453,19 +435,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.84)",
+       "transform": "translateX(0px) translateY(-8px) scale(1)",
        "opacity": 0.55,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-1.5px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -479,21 +461,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(5px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(11px) scale(0.9)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(6px)"
       }
      ]
     },
@@ -505,21 +487,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.98)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(3.5px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(9px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -569,21 +551,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(0.9400000000000001) rotate(-1.2deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(7.8px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-3.5999999999999996deg)",
+       "transform": "translateX(0px) translateY(18.2px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -595,26 +577,20 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-11.7px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-18.2px,-10.4px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(0px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-36.4px,-20.8px) scale(0.97)",
-       "opacity": 0,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
        "filter": "blur(0px)"
       }
      ]
@@ -627,19 +603,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.72)",
+       "transform": "translateX(0px) translateY(-20.8px) scale(1)",
        "opacity": 0.55,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-3.9px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -653,21 +629,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(13px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(28.6px) scale(0.9)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(6px)"
       }
      ]
     },
@@ -679,21 +655,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.9299999999999999)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(9.1px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(23.4px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -743,21 +719,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(1.012) rotate(-0.0deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(9px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-0.0deg)",
+       "transform": "translateX(0px) translateY(21px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(10px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -769,27 +745,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-13.5px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-21.0px,-12.0px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(10px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-42.0px,-24.0px) scale(0.97)",
-       "opacity": 0,
-       "filter": "blur(10px)"
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
+       "filter": "blur(0px)"
       }
      ]
     },
@@ -801,19 +771,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.72)",
+       "transform": "translateX(0px) translateY(-24px) scale(1)",
        "opacity": 0.55,
-       "filter": "blur(10px)"
+       "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-4.5px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -827,21 +797,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(15px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(33px) scale(0.9)",
        "opacity": 0,
-       "filter": "blur(10px)"
+       "filter": "blur(6px)"
       }
      ]
     },
@@ -853,21 +823,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.99)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(10.5px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(27px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(10px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -917,21 +887,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(1.0) rotate(-0.0deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(10.2px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-0.0deg)",
+       "transform": "translateX(0px) translateY(23.8px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -943,26 +913,20 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-15.3px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-23.799999999999997px,-13.600000000000001px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(0px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-47.599999999999994px,-27.200000000000003px) scale(0.97)",
-       "opacity": 0,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
        "filter": "blur(0px)"
       }
      ]
@@ -975,19 +939,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.72)",
+       "transform": "translateX(0px) translateY(-27.2px) scale(1)",
        "opacity": 0.55,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-5.1px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -1001,21 +965,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(17px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(37.4px) scale(0.9)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(6px)"
       }
      ]
     },
@@ -1027,21 +991,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.98)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(11.9px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(30.6px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(0px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -1065,7 +1029,7 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateX(0px) scale(0.82)",
+       "transform": "translateX(-6px) scale(0.82)",
        "opacity": 0.35,
        "filter": "blur(2px)"
       },
@@ -1091,21 +1055,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(0.892) rotate(-0.0deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(5.4px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-0.0deg)",
+       "transform": "translateX(0px) translateY(12.6px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(2px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -1117,27 +1081,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-8.1px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(0.0px,-0.0px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(2px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(0.0px,-0.0px) scale(0.97)",
-       "opacity": 0,
-       "filter": "blur(2px)"
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
+       "filter": "blur(0px)"
       }
      ]
     },
@@ -1149,19 +1107,19 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(0.72)",
+       "transform": "translateX(0px) translateY(-14.4px) scale(1)",
        "opacity": 0.55,
-       "filter": "blur(2px)"
+       "filter": "blur(0px)"
       },
       {
-       "offset": 0.7,
-       "transform": "scale(1.01)",
-       "opacity": 1,
+       "offset": 0.6,
+       "transform": "translateX(0px) translateY(-2.7px) scale(1)",
+       "opacity": 0.9,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       }
@@ -1175,21 +1133,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.5,
-       "transform": "translateY(24px) scale(0.72)",
+       "offset": 0.45,
+       "transform": "translateX(0px) translateY(9px) scale(1)",
        "opacity": 0.8,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(104px) scale(0.14)",
+       "transform": "translateX(0px) translateY(19.8px) scale(0.9)",
        "opacity": 0,
-       "filter": "blur(2px)"
+       "filter": "blur(6px)"
       }
      ]
     },
@@ -1201,21 +1159,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "scale(1)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
        "offset": 0.4,
-       "transform": "scale(0.8899999999999999)",
-       "opacity": 0.7,
+       "transform": "translateX(0px) translateY(6.3px) scale(1)",
+       "opacity": 0.65,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "scale(0.9)",
+       "transform": "translateX(0px) translateY(16.2px) scale(0.94)",
        "opacity": 0,
-       "filter": "blur(2px)"
+       "filter": "blur(4px)"
       }
      ]
     }
@@ -1265,21 +1223,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translateY(0) scale(1) rotate(0deg)",
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.45,
-       "transform": "translateY(4px) scale(0.982) rotate(-0.0deg)",
-       "opacity": 0.75,
+       "offset": 0.35,
+       "transform": "translateX(0px) translateY(3.6px) scale(1)",
+       "opacity": 0.7,
        "filter": "blur(0px)"
       },
       {
        "offset": 1,
-       "transform": "translateY(96px) scale(0.18) rotate(-0.0deg)",
+       "transform": "translateX(0px) translateY(8.4px) scale(0.96)",
        "opacity": 0,
-       "filter": "blur(14px)"
+       "filter": "blur(4px)"
       }
      ]
     },
@@ -1291,27 +1249,21 @@
      "keyframes": [
       {
        "offset": 0,
-       "transform": "translate(0,0) scale(1)",
-       "opacity": 1,
+       "transform": "translateX(0px) translateY(-5.4px) scale(1)",
+       "opacity": 0.4,
        "filter": "blur(0px)"
       },
       {
-       "offset": 0.3,
-       "transform": "translate(0,0) scale(0.985)",
+       "offset": 0.65,
+       "transform": "translateX(0px) translateY(0px) scale(1)",
        "opacity": 1,
        "filter": "blur(0px)"
       },
-      {
-       "offset": 0.55,
-       "transform": "translate(-8.399999999999999px,-4.800000000000001px) scale(0.99)",
-       "opacity": 0.6,
-       "filter": "blur(14px)"
-      },
       {
        "offset": 1,
-       "transform": "translate(-16.799999999999997px,-9.600000000000001px) scale(0.97)",
-       "opacity": 0,
-       "filter": "blur(14px)"
+       "transform": "translateX(0px) translateY(0px) scale(1)",
+       "opacity": 1,
+       "filter": "blur(0px)"
       }
      ]
     },
@@ -1323,19 +1275,19 @@
