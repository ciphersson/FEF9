.section .rodata

.global g_emb_face_start
.global g_emb_face_end
.balign 16
g_emb_face_start:
.incbin "assets/face_atlas.rgba"
g_emb_face_end:

.global g_emb_load_start
.global g_emb_load_end
.balign 16
g_emb_load_start:
.incbin "music/loading_screen.mp3"
g_emb_load_end:

.global g_emb_d1_start
.global g_emb_d1_end
.balign 16
g_emb_d1_start:
.incbin "music/d1.mp3"
g_emb_d1_end:

.section .note.GNU-stack,"",@progbits
