// SPDX-License-Identifier: GPL-3.0-or-later
package io.lmport;

import org.libsdl.app.SDLActivity;

/** Loads libSDL2.so and libmain.so (the Rust player) and runs SDL_main. */
public class GameActivity extends SDLActivity {
    @Override
    protected String[] getLibraries() {
        return new String[] { "c++_shared", "SDL2", "main" };
    }
}
