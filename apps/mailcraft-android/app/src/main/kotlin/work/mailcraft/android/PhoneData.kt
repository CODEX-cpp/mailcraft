// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.app.Activity
import android.app.ActivityManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationManagerCompat
import androidx.work.WorkManager
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * What the app itself keeps, beside the core's mailbox, that may name the people the owner writes
 * with or what they write about. Remove local data takes every one away, in this order. What the
 * app keeps and leaves is the owner's choices of how it looks and behaves, which name nobody.
 */
internal enum class PhoneTrace {
    /** The credential store's files, one the core no longer knows by name too. */
    SignIns,

    /** Every notification that shows, new mail's and reminders', with the buttons on them. */
    Notifications,

    /** What is kept of the new-mail groups, and of swipes the core has not heard of. */
    NoticeGroups,

    /** The reminders' alarms (they carry an event's title and place), snoozed ones too, and their keys. */
    Reminders,

    /** The senders and domains whose pictures are always downloaded, and the choice to download all. */
    PictureChoices,

    /** The cache folder: pictures downloaded for mail, and the copies of opened and shared attachments. */
    CachedFiles,

    /** The address of a sign-in that was under way. */
    PendingSignIn,

    /** The one-off background runs that wait: there is nothing left for them to take to a server. */
    QueuedWork,

    /** The rows, addresses and server answers the screens' controllers hold in memory. */
    Screens,

    /** The app's windows: what they show and were saved with, drafts included, and their pictures in Recents. */
    Windows,
}

/** Takes every [PhoneTrace] away, each by [forget], which says whether it is gone. */
internal class PhoneData(private val forget: suspend (PhoneTrace) -> Boolean) {
    /** One that fails leaves none of the others undone; true only when all are gone. */
    suspend fun forgetAll(): Boolean {
        var all = true
        for (trace in PhoneTrace.entries) {
            val gone = try {
                forget(trace)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: RuntimeException) {
                false
            }
            all = gone && all
        }
        return all
    }
}

/** The app's stores and screens as [PhoneData] takes them away. */
internal class PhoneStores(
    private val context: Context,
    private val notices: NoticeStore,
    private val reminders: ReminderScheduler,
    private val pending: PendingSignIn,
    private val screens: () -> Unit,
    /** Ends the windows from before the removal ([AppWindows]). */
    private val windows: () -> Unit,
    /** Where files are taken away: never the main thread. */
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    suspend fun forgetAll(): Boolean = PhoneData(::forget).forgetAll()

    private suspend fun forget(trace: PhoneTrace): Boolean = when (trace) {
        PhoneTrace.SignIns -> withContext(io) { emptyDirectory(signInsFolder(context)) }
        PhoneTrace.Notifications -> {
            NotificationManagerCompat.from(context).cancelAll()
            true
        }
        PhoneTrace.NoticeGroups -> withContext(io) { notices.clear() }
        PhoneTrace.Reminders -> {
            reminders.forget()
            true
        }
        PhoneTrace.PictureChoices -> withContext(io) { DevicePicturePrefs(context).forget() }
        PhoneTrace.CachedFiles -> withContext(io) { emptyDirectory(context.cacheDir) }
        PhoneTrace.PendingSignIn -> withContext(io) { pending.clear() }
        PhoneTrace.QueuedWork -> {
            val work = WorkManager.getInstance(context)
            work.cancelUniqueWork(SEND_WORK)
            work.cancelUniqueWork(REMINDERS_WORK)
            true
        }
        PhoneTrace.Screens -> {
            screens()
            true
        }
        PhoneTrace.Windows -> {
            windows()
            true
        }
    }
}

/** Removes everything under [dir], which stays; true when nothing is left in it. */
internal fun emptyDirectory(dir: File): Boolean {
    dir.listFiles().orEmpty().forEach(::clearDirectory)
    return dir.listFiles().isNullOrEmpty()
}

/** The app's windows that are alive, and starting over with a new one when the data was removed. */
internal class AppWindows(private val app: Context) {
    private val live = LinkedHashSet<Activity>()
    private var removed = false

    fun created(activity: Activity) {
        live += activity
    }

    fun destroyed(activity: Activity) {
        live -= activity
    }

    /** Where the window being made starts: on Remove local data the first time after one, as the owner left it. */
    fun startAt(): NavState =
        (if (removed) NavState().openPage(SettingsPage.RemoveData) else NavState()).also { removed = false }

    /** The data on the phone is being removed from before this start: the first window shows that page. */
    fun finishing() {
        removed = true
    }

    /**
     * Ends the windows of before this start, which are only pictures in Recents now. Those alive, or
     * being made, are this start's: nothing saved of an older one is brought back into them.
     */
    fun endOld() {
        val here = live.map { it.taskId }.toSet()
        tasks().filter { (_, info) -> endsAtStart(info.taskId, info.isRunning, here) }
            .forEach { (task, _) -> task.finishAndRemoveTask() }
    }

    // (A task that went meanwhile has no number any more, and nothing to take away.)
    private fun tasks() = app.getSystemService(ActivityManager::class.java)?.appTasks.orEmpty()
        .mapNotNull { task -> runCatching { task to task.taskInfo }.getOrNull() }

    /**
     * Ends every window, and its place in Recents with the picture the system keeps of it, and opens a
     * new one where the owner is ([front]; with none in front, the next start opens it).
     */
    fun startOver(front: Activity?) {
        removed = true
        val here = front?.taskId
        val old = live.toList()
        old.filter { it.taskId != here }.forEach { it.finishAndRemoveTask() }
        tasks().filter { (_, info) -> info.taskId != here }.forEach { (task, _) -> task.finishAndRemoveTask() }
        if (front != null) {
            front.startActivity(Intent.makeRestartActivityTask(ComponentName(app, MainActivity::class.java)))
            front.finish()
        }
    }
}

/** Whether the task numbered [task] is from before this start: no window of it runs, and none is among [live]. */
internal fun endsAtStart(task: Int, running: Boolean, live: Set<Int>): Boolean = !running && task !in live
