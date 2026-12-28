// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Looks at a recording, for a test: watch SERIAL. Says "WIDTHxHEIGHT RED GREEN BLUE", with the color in the middle, for each
// picture that is unlike the one before, and "over" when nothing comes any more.
#include <pipewire/pipewire.h>
#include <spa/param/video/format-utils.h>
#include <stdio.h>

struct all {
    struct pw_main_loop *loop;
    struct pw_stream *stream;
    struct spa_video_info_raw info;
    char last[64];
};

static void process(void *data)
{
    struct all *all = data;
    struct pw_buffer *b = pw_stream_dequeue_buffer(all->stream);
    if (!b)
        return;
    const struct spa_data *d = &b->buffer->datas[0];
    if (d->data && d->chunk->size && !(d->chunk->flags & SPA_CHUNK_FLAG_CORRUPTED)) {
        const uint32_t w = all->info.size.width, h = all->info.size.height;
        const uint8_t *p = (const uint8_t *)d->data + d->chunk->offset + (h / 2) * d->chunk->stride + (w / 2) * 4;
        const int is_bgr = all->info.format == SPA_VIDEO_FORMAT_BGRx || all->info.format == SPA_VIDEO_FORMAT_BGRA;
        char text[64];
        snprintf(text, sizeof text, "%ux%u %d %d %d", w, h, p[is_bgr ? 2 : 0], p[1], p[is_bgr ? 0 : 2]);
        if (strcmp(text, all->last))
            puts(strcpy(all->last, text));
    }
    pw_stream_queue_buffer(all->stream, b);
}

static void format(void *data, uint32_t id, const struct spa_pod *param)
{
    struct all *all = data;
    if (!param || id != SPA_PARAM_Format || spa_format_video_raw_parse(param, &all->info) < 0)
        return;
    uint8_t space[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(space, sizeof space);
    const struct spa_pod *params[] = {spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
        SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int((1 << SPA_DATA_MemPtr) | (1 << SPA_DATA_MemFd)))};
    pw_stream_update_params(all->stream, params, 1);
}

static void changed(void *data, enum pw_stream_state old, enum pw_stream_state now, const char *error)
{
    struct all *all = data;
    if (now == PW_STREAM_STATE_ERROR || now == PW_STREAM_STATE_UNCONNECTED || (old == PW_STREAM_STATE_STREAMING && now == PW_STREAM_STATE_PAUSED)) {
        printf("over%s%s\n", error ? " " : "", error ? error : "");
        pw_main_loop_quit(all->loop);
    }
}

static const struct pw_stream_events events = {PW_VERSION_STREAM_EVENTS, .state_changed = changed, .param_changed = format, .process = process};

int main(int count, char **words)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    pw_init(&count, &words);
    struct all all = {.loop = pw_main_loop_new(NULL)};
    struct pw_properties *about = pw_properties_new(PW_KEY_MEDIA_TYPE, "Video", PW_KEY_MEDIA_CATEGORY, "Capture", PW_KEY_MEDIA_ROLE, "Screen", PW_KEY_TARGET_OBJECT, words[1], NULL);
    all.stream = pw_stream_new_simple(pw_main_loop_get_loop(all.loop), "watch", about, &events, &all);
    uint8_t space[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(space, sizeof space);
    const struct spa_pod *params[] = {spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat,
        SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video), SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw),
        SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(5, SPA_VIDEO_FORMAT_BGRx, SPA_VIDEO_FORMAT_BGRx, SPA_VIDEO_FORMAT_BGRA, SPA_VIDEO_FORMAT_RGBx, SPA_VIDEO_FORMAT_RGBA),
        SPA_FORMAT_VIDEO_size, SPA_POD_CHOICE_RANGE_Rectangle(&SPA_RECTANGLE(1280, 800), &SPA_RECTANGLE(1, 1), &SPA_RECTANGLE(16384, 16384)),
        SPA_FORMAT_VIDEO_framerate, SPA_POD_CHOICE_RANGE_Fraction(&SPA_FRACTION(0, 1), &SPA_FRACTION(0, 1), &SPA_FRACTION(1000, 1)))};
    if (pw_stream_connect(all.stream, PW_DIRECTION_INPUT, PW_ID_ANY, PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_DONT_RECONNECT, params, 1) < 0)
        return 1;
    return pw_main_loop_run(all.loop);
}
