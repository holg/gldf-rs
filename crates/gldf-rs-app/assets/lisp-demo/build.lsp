; ═══════════════════════════════════════════════════════════════
; λ Lisp REPL — build a luminaire from a script + a file-drop
; ═══════════════════════════════════════════════════════════════
;
; Hit ▶ Run — that's it. The demo source files are bundled with the
; app, so the script fetches them automatically and builds the whole
; product (no forms, no JSON, no file-drop). If you run your own script
; referencing files that AREN'T bundled, you'll be asked to drop those.
; Open Overview / Files / Variants after the run to see the result.
;
; (Open this panel from the 3D design view instead to get the camera +
;  tilt animation script — as long as you haven't edited this one.)
;
; ── Header: every file this script needs (auto-fetched if bundled) ─
(NEEDS-FILES "middle.ldt" "narrow.ldt" "wide.ldt" "emergency.ldt"
             "sensor.ldt" "example_007.l3d" "spectrum_2700K.spd"
             "product_picture.jpg")

; ── Step 1 — build the core product (one call, fully XSD-valid) ──
; (GLDF-WIZARD manufacturer name author photometry geometry variant sensor emergency)
; Same builder as "+ Create new GLDF": mints the header id + creation
; time, a light source, an emitter bound to the photometry, a variant,
; the L3D geometry, a Sensor, and the emergency beam photometry.
(GLDF-WIZARD "Prolumia" "Lumina Pro" "Holger Trahe"
             "middle.ldt" "example_007.l3d" "RAL6018 — middle"
             "sensor.ldt" "emergency.ldt")

; After GLDF-WIZARD the catalog holds (in mint order):
;   photometry_1 = middle (bound to emitter_1)   photometry_2 = emergency
;   lightsource_1   emitter_1   geometry_1   sensor_1   variant index 0
;
; ── Step 2 — embed the rest of the optical range ───────────────
(GLDF-ADD-PHOTOMETRY "narrow.ldt")     ; → photometry_3
(GLDF-ADD-PHOTOMETRY "wide.ldt")       ; → photometry_4

; ── Step 3 — FOUR light sources, one per CCT (explicit ids) ────
; The wizard already made one (lightsource_1, our 4000K). Add the rest
; so each variant can glow at its own colour temperature in 3D.
(GLDF-ADD-LIGHTSOURCE "ls_3000k" "LED 3000K warm"    3000 18.5)
(GLDF-ADD-LIGHTSOURCE "ls_5000k" "LED 5000K cool"    5000 18.5)
(GLDF-ADD-LIGHTSOURCE "ls_emerg" "LED 3000K emergency" 3000 3.0)

; ── Step 4 — emitters with EXPLICIT ids + lumens (no 0lm gaps) ─
; (GLDF-ADD-EMITTER id photometry light-source leo lumens)
; The explicit id is what the variant binds below — stable, no auto-id
; guessing. The wizard already made emitter_1 (middle/4000K, 0lm) which
; we DON'T use; these 8 cover every LEO.
(GLDF-ADD-EMITTER "em_v0_leo0" "photometry_3" "lightsource_1" "LEO0" 1600) ; v0 narrow 4000K
(GLDF-ADD-EMITTER "em_v0_leo1" "photometry_4" "lightsource_1" "LEO1" 1600) ; v0 wide   4000K
(GLDF-ADD-EMITTER "em_v1_leo0" "photometry_4" "ls_3000k"      "LEO0" 1800) ; v1 wide   3000K
(GLDF-ADD-EMITTER "em_v1_leo1" "photometry_3" "ls_3000k"      "LEO1" 1800) ; v1 narrow 3000K
(GLDF-ADD-EMITTER "em_v2_leo0" "photometry_1" "ls_5000k"      "LEO0" 2200) ; v2 middle 5000K
(GLDF-ADD-EMITTER "em_v2_leo1" "photometry_1" "ls_5000k"      "LEO1" 2200) ; v2 middle 5000K
(GLDF-ADD-EMITTER "em_v3_leo0" "photometry_2" "ls_emerg"      "LEO0" 800)  ; v3 emergency

; ── Step 5 — product-wide marketing + electrical + mechanical ──
; First arg is the scope: -1 / "product" = product default, 0/1/2… = variant.
(GLDF-APPLICATIONS  -1 "Interior: Office" "Interior: Industry/Craft")
(GLDF-MARKET        -1 "Europe")
(GLDF-MARKET        -1 "DACH")          ; second market region
(GLDF-APPROVAL      -1 "ENEC")          ; product-wide approval mark
(GLDF-ELECTRICAL    -1 "II" "IP20")     ; safety class ∈ {0,I,0I,II,III}
(GLDF-MECHANICAL    -1 "IK08" 1.4)      ; IK rating + weight (kg)
(GLDF-SIZE          -1 170 90 55)       ; length × width × height (mm)
(GLDF-EMERGENCY     -1 "Guide Light" 5 100)  ; type, 5 h runtime, 100 lm
(GLDF-PRODUCT-PICTURE "product_picture.jpg")  ; product photo

; ── Sensor: round PIR motion detector ──────────────────────────
(GLDF-ADD-SENSOR-EMITTER "sensor_1")
(GLDF-SENSOR-CHARS 0 "Round" "Passive Infrared" "Motion Detector")

; ── Step 6 — create ALL variants first (so auto ids are stable) ─
; The wizard already made variant_1; add three more → variant_2..4.
; (Renaming BEFORE adding would free variant_1 and the next add would
;  reuse it — so add all, THEN rename.)
(GLDF-ADD-VARIANT "v1")
(GLDF-ADD-VARIANT "v2")
(GLDF-ADD-VARIANT "v3")
(GLDF-RENAME-VARIANT "variant_1" "v_ral6018_yellowgreen")
(GLDF-RENAME-VARIANT "variant_2" "v_ral1023_trafficyellow")
(GLDF-RENAME-VARIANT "variant_3" "v_ral9003_signalwhite")
(GLDF-RENAME-VARIANT "variant_4" "v_ral9005_emergency")

; A GTIN per variant (an unwritten must-have for real catalogues).
(GLDF-VARIANT-GTIN 0 "4260000000041")
(GLDF-VARIANT-GTIN 1 "4260000000042")
(GLDF-VARIANT-GTIN 2 "4260000000043")
(GLDF-VARIANT-GTIN 3 "4260000000044")

; ── Step 7 — per variant: light (2 LEOs) + RAL colour + approval ─
(GLDF-VARIANT-GEOMETRY 0 "geometry_1" "em_v0_leo0" "LEO0" "em_v0_leo1" "LEO1")
(GLDF-HOUSING-COLOR 0 6018 "Yellow Green")
(GLDF-APPROVAL      0 "ENEC")
(GLDF-VARIANT-GEOMETRY 1 "geometry_1" "em_v1_leo0" "LEO0" "em_v1_leo1" "LEO1")
(GLDF-HOUSING-COLOR 1 1023 "Traffic Yellow")
(GLDF-APPROVAL      1 "ENEC")
(GLDF-VARIANT-GEOMETRY 2 "geometry_1" "em_v2_leo0" "LEO0" "em_v2_leo1" "LEO1")
(GLDF-HOUSING-COLOR 2 9003 "Signal White")
(GLDF-APPROVAL      2 "ENEC")
(GLDF-VARIANT-GEOMETRY 3 "geometry_1" "em_v3_leo0" "LEO0")
(GLDF-HOUSING-COLOR 3 9005 "Jet Black")
(GLDF-APPROVAL      3 "CE")

; ── Step 8 — switch to the 3D Design view + play the choreography ─
; (GLDF-SHOW-3D) mounts the Bevy canvas on demand; the SLEEP gives it
; time to load before the first camera move. Then the hero shot: tilt
; the heads, dip under the lamp for each colour reveal, fly back.
(GLDF-SHOW-3D)
(SLEEP 2500)
(RESET-TILTS)
(GLDF-VARIANT-SET 0)
(CAMERA-SET 2.619 2.303 4.968  1.987 1.870 2.657)
(ANIMATE-TILT "l3d://LEO0" 33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" 33.0 0.0 0.0  2000.0)
(SLEEP 500)
(ANIMATE-TILT "l3d://LEO0" -33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" -33.0 0.0 0.0  2000.0)
(ANIMATE-CAMERA 2.338 2.303 3.395  2.068 2.640 2.464  1500.0)
(GLDF-VARIANT-SET 1)
(SLEEP 1500)
(ANIMATE-CAMERA 2.619 2.303 4.968  1.987 1.870 2.657  1500.0)
(ANIMATE-TILT "l3d://LEO0" 33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" 33.0 0.0 0.0  2000.0)
(ANIMATE-CAMERA 2.338 2.303 3.395  2.068 2.640 2.464  1500.0)
(GLDF-VARIANT-SET 2)
(SLEEP 1500)
(ANIMATE-CAMERA 2.619 2.303 4.968  1.987 1.870 2.657  1500.0)
(ANIMATE-TILT "l3d://LEO0" -33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" -33.0 0.0 0.0  2000.0)
(ANIMATE-CAMERA 2.338 2.303 3.395  2.068 2.640 2.464  1500.0)
(GLDF-VARIANT-SET 3)
(SLEEP 1500)
(ANIMATE-CAMERA 2.619 2.303 4.968  1.987 1.870 2.657  1500.0)
(ANIMATE-TILT "l3d://LEO0" 0.0 0.0 0.0  1500.0)
(ANIMATE-TILT "l3d://LEO1" 0.0 0.0 0.0  1500.0)

; ───────────────────────────────────────────────────────────────
; Verb reference
; ── Build-from-scratch (creates header + LS + emitter scaffolding) ─
;   (GLDF-WIZARD manufacturer name author photometry geometry variant
;                sensor emergency)        ; "" or omit to skip a field
; ── Refine an existing product ─────────────────────────────────
;   (GLDF-SET-MANUFACTURER s) (GLDF-SET-AUTHOR s) (GLDF-SET-NAME s)
;   (GLDF-ADD-PHOTOMETRY "x.ldt"|"x.ies")  ; file must be in NEEDS-FILES
;   (GLDF-ADD-SENSOR     "x.sensldt"|"x.sensxml")
;   (GLDF-SET-GEOMETRY   "x.l3d")
;   (GLDF-ADD-SPECTRUM   "x.spd" "lightsource-id")
;   (GLDF-ADD-LIGHTSOURCE "id" "name" cct-kelvin [power-w])
;   (GLDF-ADD-EMITTER    "emitter-id" "photometry" "lightsource" [LEO] [lumens])
;   (GLDF-ADD-SENSOR-EMITTER "sensor-id")
;   (GLDF-ADD-VARIANT    "name")   (GLDF-RENAME-VARIANT "old-id" "new-id")
;   (GLDF-VARIANT-GEOMETRY variant-index "geometry-id" "emitter" "LEO" [...])
;   (GLDF-LUMENS         "emitter-id" lumens)   ; or pass lumens to ADD-EMITTER
; ── Metadata (scope: -1/"product" = product default, 0/1/… = variant) ─
;   (GLDF-HOUSING-COLOR scope ral "name")   ; RAL number + colour name
;   (GLDF-APPLICATIONS  scope "app" [app …]) ; full XSD taxonomy strings
;   (GLDF-MARKET        scope "region")      ; call again for more regions
;   (GLDF-APPROVAL      scope "mark")        ; e.g. "ENEC", "CE"
;   (GLDF-ELECTRICAL    scope "safety" "ip") ; safety ∈ {0,I,0I,II,III}
;   (GLDF-MECHANICAL    scope "IK-rating" weight-kg)
;   (GLDF-SIZE          scope length width [height])     ; mm
;   (GLDF-EMERGENCY     scope "Guide Light" hours flux)  ; type, h, lm
;   (GLDF-VARIANT-GTIN  variant-index "GTIN")
;   (GLDF-SENSOR-CHARS  sensor-index "Round" "Passive Infrared" "Motion Detector")
;   (GLDF-PRODUCT-PICTURE "file.jpg" ["Product Picture"])
; NOTE: the granular verbs add to an EXISTING product. Start every
; from-scratch build with (GLDF-WIZARD …) so the file validates.
