// The engine's platform layer: no window, only two pipes.
//
// stdout, per frame: 256 colors of 3 bytes (R, G, B), then 320 x 200 color indices.
// stdin, two bytes per message: kind and value. 0: key released, 1: key pressed (the value is one
// of doomkeys.h), 2: pause (value 1) or go on (value 0). The end of stdin ends the program.

#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <windows.h>

// Windows and the engine both name these.
#undef KEY_EVENT

#include "doomgeneric.h"

#define WIDTH 320
#define HEIGHT 200
#define COLORS (256 * 3)

// As in i_video.h, which does not go together with windows.h.
struct color {
    uint32_t b : 8;
    uint32_t g : 8;
    uint32_t r : 8;
    uint32_t a : 8;
};
extern struct color colors[256];

static HANDLE s_In;
static int s_Out = -1;
static uint32_t s_PausedMs = 0;

// Next message, if one is waiting (or when it comes, with `wait`).
static int read_message(unsigned char message[2], int wait)
{
    DWORD ready = 0, got = 0, done = 0;

    if (!wait)
    {
        if (!PeekNamedPipe(s_In, NULL, 0, NULL, &ready, NULL))
            ExitProcess(0);
        if (ready < 2)
            return 0;
    }
    while (done < 2)
    {
        if (!ReadFile(s_In, message + done, 2 - done, &got, NULL) || got == 0)
            ExitProcess(0);
        done += got;
    }
    return 1;
}

int DG_GetKey(int *pressed, unsigned char *key)
{
    unsigned char m[2];

    while (read_message(m, 0))
    {
        if (m[0] == 2)
        {
            // The game's clock stops too: otherwise it would run to catch up.
            uint32_t since = GetTickCount();
            while (m[0] != 2 || m[1] != 0)
                read_message(m, 1);
            s_PausedMs += GetTickCount() - since;
            continue;
        }
        *pressed = m[0];
        *key = m[1];
        return 1;
    }
    return 0;
}

void DG_DrawFrame()
{
    static unsigned char frame[COLORS + WIDTH * HEIGHT];
    int i, done = 0;

    for (i = 0; i < 256; i++)
    {
        frame[i * 3] = colors[i].r;
        frame[i * 3 + 1] = colors[i].g;
        frame[i * 3 + 2] = colors[i].b;
    }
    memcpy(frame + COLORS, DG_ScreenBuffer, WIDTH * HEIGHT);
    while (done < (int)sizeof(frame))
    {
        int n = _write(s_Out, frame + done, sizeof(frame) - done);
        if (n <= 0)
            ExitProcess(0);
        done += n;
    }
}

void DG_Init()
{
}

void DG_SleepMs(uint32_t ms)
{
    Sleep(ms);
}

uint32_t DG_GetTicksMs()
{
    return GetTickCount() - s_PausedMs;
}

void DG_SetWindowTitle(const char *title)
{
    (void)title;
}

void host_run(int argc, char **argv)
{
    s_In = GetStdHandle(STD_INPUT_HANDLE);
    // The frames keep the pipe for themselves: what the engine prints goes to stderr.
    s_Out = _dup(_fileno(stdout));
    if (s_Out < 0)
        exit(1);
    _setmode(s_Out, _O_BINARY);
    if (_dup2(_fileno(stderr), _fileno(stdout)) != 0)
        exit(1);
    setvbuf(stdout, NULL, _IONBF, 0);

    doomgeneric_Create(argc, argv);
    for (;;)
        doomgeneric_Tick();
}
