// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.annotation.SuppressLint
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
    private val windows: AppWindows,
    private val screens: () -> Unit,
    private val front: () -> Activity?,
    /** Takes the files of the credential store away whole; true when none is left. */
    private val signIns: () -> Boolean,
    /** Where files are taken away: never the main thread. */
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    /**
     * The core's part of a removal is over; whether all of the app's is gone too. The sign-ins' files go
     * whole only when the core let go of them by name ([coreDone]): else it tries again with its list.
     */
    suspend fun removed(coreDone: Boolean): Boolean {
        val signInsGone = !coreDone || withContext(io) { runCatching { signIns() }.getOrDefault(false) }
        return PhoneData(::forget).forgetAll() && signInsGone
    }

    private suspend fun forget(trace: PhoneTrace): Boolean = when (trace) {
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
            val counted = withContext(io) { Removals(context).count() }
            windows.startOver(front())
            counted
        }
    }
}

/** Removes everything under [dir], which stays; true when nothing is left in it. */
internal fun emptyDirectory(dir: File): Boolean {
    dir.listFiles().orEmpty().forEach(::clearDirectory)
    return dir.listFiles().isNullOrEmpty()
}

/**
 * How often the data on this phone was removed: a number and nothing else. A window that the system
 * brings back with what was saved of it before a removal is opened as new instead ([current]).
 */
internal class Removals(context: Context) {
    private val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    val current: Int get() = runCatching { prefs.getInt(COUNT, 0) }.getOrDefault(0)

    /** One more removal; true when it is on disk. */
    // (The KTX `edit {}` gives no answer, and this one is needed.)
    @SuppressLint("UseKtx")
    fun count(): Boolean = prefs.edit().putInt(COUNT, current + 1).commit()

    companion object {
        private const val FILE = "removals"
        private const val COUNT = "count"

        /** Where a window keeps the count it was saved at. */
        const val SAVED_AT = "work.mailcraft.android.removals"
    }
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

    /**
     * Ends every window, and its place in Recents with the picture the system keeps of it, and opens a
     * new one where the owner is ([front]; with none in front, the next start opens it).
     */
    fun startOver(front: Activity?) {
        removed = true
        val here = front?.taskId
        val old = live.toList()
        old.filter { it.taskId != here }.forEach { it.finishAndRemoveTask() }
        app.getSystemService(ActivityManager::class.java)?.appTasks.orEmpty().forEach { task ->
            // (A task that went meanwhile has no number any more, and nothing to take away.)
            val number = runCatching { task.taskInfo.taskId }.getOrNull()
            if (number != null && number != here) task.finishAndRemoveTask()
        }
        if (front != null) {
            front.startActivity(Intent.makeRestartActivityTask(ComponentName(app, MainActivity::class.java)))
            front.finish()
        }
    }
}
