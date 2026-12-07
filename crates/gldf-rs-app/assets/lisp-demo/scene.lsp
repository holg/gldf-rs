; ═══════════════════════════════════════════════════════════════
; λ Lisp REPL — 3D design choreography (camera + tilt)
; ═══════════════════════════════════════════════════════════════
;
; Hit ▶ Run to play. ■ Stop interrupts mid-run; ▶ Run again to replay.
;
; ── Signatures (the ones this script uses) ─────────────────────
;   (CAMERA-SET     ex ey ez tx ty tz)         ; snap; eye + look-at target
;   (ANIMATE-CAMERA ex ey ez tx ty tz ms)      ; smooth glide over ms
;   (LUMINAIRE-TILT  joint x-deg y-deg z-deg)  ; snap one joint, target Euler XYZ
;   (ANIMATE-TILT    joint x-deg y-deg z-deg ms) ; smooth rotation over ms
;   (RESET-TILTS)                              ; snap all joints back to L3D defaults
;   (SLEEP ms)                                 ; pause before the next command
;   (GLDF-VARIANT-SET idx)                     ; swap active variant
;
; ── More signatures (room + getters; not used below) ───────────
;   (SET-AMBIENT brightness)                   ; 0 = off; 50 dramatic; 150 neutral
;   (SET-ROOM-SIZE w l h)                      ; metres
;   (SET-WALLS-COLOR r g b)                    ; 0–1 linear sRGB
;   (SET-FLOOR-COLOR r g b)
;   (SET-CEILING-COLOR r g b)
;   (SET-WALLS-REFLECTANCE v)                  ; 0 = matte; 1 = mirror
;   (SET-FLOOR-REFLECTANCE v)
;   (SET-CEILING-REFLECTANCE v)
;   (GET-AMBIENT) (GET-ROOM-SIZE) (GET-CAMERA) (GET-WALLS-COLOR) …
;   (GLDF-VARIANT-COUNT) (GLDF-VARIANT-NAMES) (GLDF-MANUFACTURER)
;
; ── Notes ──────────────────────────────────────────────────────
; * The three angles for ANIMATE-TILT are ONE TARGET (x, y, z) Euler
;   rotation, not three keyframes. The joint animates from its
;   current pose to that target over the duration.
; * Joints are L3D LEO partNames addressed as "l3d://LEO0" /
;   "l3d://LEO1". The L3D loader tags the entire head OBJ with that
;   name, so the WHOLE head tilts, not just the lit disc.
; * Press the C key over the 3D canvas to capture the current camera
;   pose into the panel as a fresh (CAMERA-SET …) line.
;
; ═══════════════════════════════════════════════════════════════
;  Trahe ACME hero choreography (~28s)
;
;  Each variant gets: tilt the heads, dip the camera under the
;  lamp for the colour reveal, then fly back to the hero pose
;  before starting the next variant.
; ═══════════════════════════════════════════════════════════════
(RESET-TILTS)
(GLDF-VARIANT-SET 0)
(CAMERA-SET 2.619 2.303 4.968  1.987 1.870 2.657)

; Variant 0 — yellow-green hero
(ANIMATE-TILT "l3d://LEO0" 33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" 33.0 0.0 0.0  2000.0)
(SLEEP 500)
(ANIMATE-TILT "l3d://LEO0" -33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" -33.0 0.0 0.0  2000.0)

; Dip under the lamp, swap variant, fly back to hero
(ANIMATE-CAMERA 2.338 2.303 3.395  2.068 2.640 2.464  1500.0)
(GLDF-VARIANT-SET 1)
(SLEEP 1500)
(ANIMATE-CAMERA 2.619 2.303 4.968  1.987 1.870 2.657  1500.0)

; Variant 1 — traffic yellow
(ANIMATE-TILT "l3d://LEO0" 33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" 33.0 0.0 0.0  2000.0)

; Dip, swap, back to hero
(ANIMATE-CAMERA 2.338 2.303 3.395  2.068 2.640 2.464  1500.0)
(GLDF-VARIANT-SET 2)
(SLEEP 1500)
(ANIMATE-CAMERA 2.619 2.303 4.968  1.987 1.870 2.657  1500.0)

; Variant 2 — signal white
(ANIMATE-TILT "l3d://LEO0" -33.0 0.0 0.0  2000.0)
(ANIMATE-TILT "l3d://LEO1" -33.0 0.0 0.0  2000.0)

; Final return to hero + zero tilt — clean re-runnable end state
(ANIMATE-CAMERA 2.619 2.303 4.968  1.987 1.870 2.657  1500.0)
(ANIMATE-TILT "l3d://LEO0" 0.0 0.0 0.0  1500.0)
(ANIMATE-TILT "l3d://LEO1" 0.0 0.0 0.0  1500.0)
;(CAMERA-SET 2.338 2.303 3.395  2.068 2.640 2.464)
