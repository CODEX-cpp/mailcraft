// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.view.MotionEvent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.motionEventSpy
import androidx.compose.ui.platform.LocalWindowInfo
import kotlinx.coroutines.delay

/** How long a question another app raised is on screen and in focus before it takes a yes. */
internal const val SEEN_MS = 1_000L

/** A touch that came through a window of another app, or while one covered part of this one. */
private const val COVERED = MotionEvent.FLAG_WINDOW_IS_OBSCURED or MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED

/**
 * When a question that another app raised takes a yes: once it has been [seen] for a while, so that a
 * tap meant for what was on screen before is none, and never by a touch through or under
 * another app's window, whose words the owner may have read instead of these.
 */
internal class OutsideYes {
    /** It has been on screen and in focus for [SEEN_MS], without a break until now. */
    var seen by mutableStateOf(false)
        private set

    /** The last touch came with another app's window over this one. */
    var covered by mutableStateOf(false)
        private set

    /** The question came into [focus] or lost it: seen once [wait] is over (called off without it). */
    suspend fun focused(focus: Boolean, wait: suspend () -> Unit) {
        seen = false
        if (!focus) return
        wait()
        seen = true
    }

    /** A touch of the question, each event of it with its [flags]; one covered at any moment stays so to its end. */
    fun touched(down: Boolean, flags: Int) {
        covered = flags and COVERED != 0 || (covered && !down)
    }

    fun answer(yes: () -> Unit) {
        if (seen && !covered) yes()
    }
}

/**
 * The one form of a question that another app raised (a file it handed over): every such question goes through here, as
 * [OutsideYes] says when it takes a yes. A no is taken at once.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun OutsideQuestion(
    texts: Texts,
    title: String,
    yes: String,
    onYes: () -> Unit,
    onNo: () -> Unit,
    guard: OutsideYes = remember { OutsideYes() },
    content: @Composable ColumnScope.() -> Unit,
) {
    AlertDialog(
        onDismissRequest = onNo,
        title = { Text(title) },
        text = {
            // (Read in here: the dialog is a window of its own, with a focus of its own.)
            val focus = LocalWindowInfo.current.isWindowFocused
            LaunchedEffect(focus) {
                guard.focused(focus) {
                    withFrameNanos {}
                    delay(SEEN_MS)
                }
            }
            Column(
                modifier = Modifier.motionEventSpy {
                    guard.touched(down = it.actionMasked == MotionEvent.ACTION_DOWN, it.flags)
                },
            ) {
                content()
                if (guard.covered) {
                    Text(
                        texts.t("Another app is showing over this question. Close it, then answer."),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                TextButton(
                    onClick = { guard.answer(onYes) },
                    enabled = guard.seen,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(yes) }
                TextButton(onClick = onNo, modifier = Modifier.fillMaxWidth()) { Text(texts.t("Cancel")) }
            }
        },
        confirmButton = {},
    )
}
