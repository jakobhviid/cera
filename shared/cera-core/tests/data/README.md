`probe.heic`: a 64-pixel HEIC (HEVC, as phones write them), made for Vox Nubis's check of whether a system decodes
HEIC (`linux/vox-nubis/src/probe.heic` there, the same maintainer's), used here to test that a HEIF picture is told by
its bytes and its size read from its boxes, and by the GNOME app's preview test where the system decodes HEVC.
