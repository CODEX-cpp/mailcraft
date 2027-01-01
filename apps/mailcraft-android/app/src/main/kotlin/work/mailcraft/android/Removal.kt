// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What says, over a restart too, that a removal of the data on this phone has begun and is not over. */
internal interface RemovalMark {
    val underWay: Boolean

    /** A removal begins; true when that is on disk. */
    fun begin(): Boolean

    /** Nothing is left to remove; true when that is on disk. */
    fun end(): Boolean
}

/**
 * [RemovalMark] in the app's private preferences, with how often the data was removed: numbers and
 * nothing else. What was saved of a window made before the [current] removal began is not brought back.
 */
internal class Removals(private val prefs: SharedPreferences) : RemovalMark {
    constructor(context: Context) : this(context.getSharedPreferences(FILE, Context.MODE_PRIVATE))

    val current: Int get() = runCatching { prefs.getInt(COUNT, 0) }.getOrDefault(0)

    override val underWay: Boolean get() = runCatching { prefs.getBoolean(UNDER_WAY, false) }.getOrDefault(false)

    // (The KTX `edit {}` gives no answer, and this one is needed.)
    @SuppressLint("UseKtx")
    override fun begin(): Boolean = prefs.edit().putInt(COUNT, current + 1).putBoolean(UNDER_WAY, true).commit()

    @SuppressLint("UseKtx")
    override fun end(): Boolean = prefs.edit().remove(UNDER_WAY).commit()

    companion object {
        private const val FILE = "removals"
        private const val COUNT = "count"
        private const val UNDER_WAY = "under_way"

        /** Where a window keeps the count it was made at. */
        const val MADE_AT = "work.mailcraft.android.removals"
    }
}

/**
 * Whether the cache folder may be written. Closed from the moment a removal begins until it is over,
 * and for good to what was made before one: a picture that comes late is not kept after it.
 */
internal class CacheGate {
    private var closed = false

    /** How many removals have begun; what writes remembers the one it was made at. */
    @get:Synchronized
    var removals = 0
        private set

    @Synchronized
    fun close() {
        closed = true
        removals += 1
    }

    @Synchronized
    fun reopen() {
        closed = false
    }

    /** Runs [write], which [close] waits for, or gives null: closed, or asked by what is from before a removal. */
    @Synchronized
    fun <T : Any> write(madeAt: Int = removals, write: () -> T): T? =
        if (closed || madeAt != removals) null else write()
}

/** The one gate of the app's cache folder. */
internal val cacheGate = CacheGate()

/**
 * One removal of the data on this phone. The [mark] is written before anything goes and taken away
 * last, when nothing is left: one that is cut short, whatever the step, is found at the next start
 * and run again from the top ([MailCraftApplication]), before anything else of the app.
 */
internal class RemovalRun(
    private val mark: RemovalMark,
    private val gate: CacheGate,
    /** Where the mark is written: never the main thread. */
    private val io: CoroutineDispatcher = Dispatchers.IO,
    /** Takes away all the app keeps beside the mailbox ([PhoneData]); true when it is gone. */
    private val phone: suspend () -> Boolean,
) {
    /**
     * Removes the mailbox by [core] (true when it is gone), then the rest whatever that came to. Only
     * both are a removal. (A disk that won't take the mark is no reason to keep the mail.)
     */
    suspend fun run(core: suspend () -> Boolean): Boolean {
        gate.close()
        withContext(io) { mark.begin() }
        val coreGone = core()
        val phoneGone = phone()
        return coreGone && phoneGone && over()
    }

    /** The owner was told that some of it is still here and keeps it: the next start removes nothing. */
    suspend fun keepTheRest() {
        over()
    }

    private suspend fun over(): Boolean = withContext(io) { mark.end() }.also { if (it) gate.reopen() }
}
