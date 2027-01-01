// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:Suppress("MaxLineLength")

package work.mailcraft.android

import android.content.SharedPreferences
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Remove local data is finished whatever cuts it short, and nothing of before is written after it. */
class RemovalTest {
    @get:Rule
    val tmp = TemporaryFolder()

    /** The process ends here. */
    private class Ended : Error()

    /** What is on a phone, over the app's restarts; the process ends before step [endsAt]. */
    private class Phone : RemovalMark {
        var mailbox = true
        val traces = PhoneTrace.entries.toMutableSet()
        var endsAt = Int.MAX_VALUE
        var steps = 0
        var stuck: PhoneTrace? = null
        override var underWay = false

        private fun step() {
            if (steps == endsAt) throw Ended()
            steps += 1
        }

        override fun begin(): Boolean {
            step()
            underWay = true
            return true
        }

        override fun end(): Boolean {
            step()
            underWay = false
            return true
        }

        fun run() = RemovalRun(this, CacheGate(), Dispatchers.Unconfined) {
            PhoneData {
                step()
                if (it != stuck) traces -= it
                it != stuck
            }.forgetAll()
        }

        suspend fun remove() = run().run {
            step()
            mailbox = false
            true
        }
    }

    @Test
    fun aRemovalCutShortAtAnyStepIsFinishedAtTheNextStart() = runBlocking {
        val whole = Phone().apply { assertTrue(remove()) }.steps
        assertEquals("the mark, the mailbox, every trace, the mark", PhoneTrace.entries.size + 3, whole)
        for (endsAt in 0 until whole) {
            val phone = Phone().apply { this.endsAt = endsAt }
            assertTrue(runCatching { phone.remove() }.exceptionOrNull() is Ended)
            // Nothing had gone when there is no mark: the removal had not begun.
            assertEquals("step $endsAt", endsAt > 0, phone.underWay)
            if (!phone.underWay) {
                assertTrue(phone.mailbox && phone.traces.size == PhoneTrace.entries.size)
                continue
            }
            // The next start.
            phone.endsAt = Int.MAX_VALUE
            assertTrue(phone.remove())
            assertFalse("step $endsAt", phone.mailbox || phone.underWay || phone.traces.isNotEmpty())
        }
    }

    @Test
    fun whatCouldNotGoIsTriedAgainAtTheNextStartUnlessTheOwnerKeepsIt() = runBlocking {
        for (stuck in PhoneTrace.entries) {
            val phone = Phone().apply { this.stuck = stuck }
            assertFalse(phone.remove())
            assertEquals(setOf(stuck), phone.traces)
            assertTrue(phone.underWay)
            phone.run().keepTheRest()
            assertFalse(phone.underWay)
        }
        // The mailbox that stays doesn't keep the rest here, nor is it a removal.
        val phone = Phone()
        assertFalse(phone.run().run { false })
        assertTrue(phone.traces.isEmpty() && phone.underWay)
    }

    @Test
    fun aPictureFromBeforeARemovalIsNotKeptAfterIt() = runBlocking {
        val gate = CacheGate()
        val dir = File(tmp.root, "pictures")
        fun cache() = PictureCache(dir, SniffingCheck, gate = gate)
        val before = cache()
        assertTrue(before.put("https://example.org/a.png", B.png))
        val phone = Phone()
        val run = RemovalRun(phone, gate, Dispatchers.Unconfined) {
            assertTrue(emptyDirectory(dir))
            // A download that ends while the rest goes, for a window of before and for a new one.
            assertFalse(before.put("https://example.org/b.png", B.png))
            assertFalse(cache().put("https://example.org/b.png", B.png))
            assertNull(gate.write { true })
            true
        }
        assertTrue(run.run { true })
        assertFalse("and after it", before.put("https://example.org/c.png", B.png))
        assertEquals(0, dir.listFiles().orEmpty().size)
        assertTrue(cache().put("https://example.org/d.png", B.png))
        assertNotNull(gate.write { true })
    }

    @Test
    fun theMarkIsKeptAndEveryRemovalCounts() {
        val prefs = MemoryPreferences()
        val removals = Removals(prefs)
        assertFalse(removals.underWay)
        assertTrue(removals.begin())
        // (As a later start reads it.)
        assertTrue(Removals(prefs).underWay)
        assertEquals(1, Removals(prefs).current)
        assertTrue(removals.end())
        assertFalse(Removals(prefs).underWay)
        removals.begin()
        assertEquals("a window of before the second is told from one after it", 2, Removals(prefs).current)
        prefs.refuses = true
        assertFalse(removals.end())
    }

    @Test
    fun onlyTheWindowsOfBeforeAreEndedAtAStart() {
        assertTrue(endsAtStart(7, running = false, live = setOf(8)))
        assertFalse("one that is being made", endsAtStart(7, running = true, live = emptySet()))
        assertFalse(endsAtStart(8, running = false, live = setOf(8)))
    }

    /** Preferences in memory; [refuses] is a disk that takes nothing. */
    private class MemoryPreferences : SharedPreferences {
        private val kept = HashMap<String, Any?>()
        var refuses = false

        override fun getAll(): Map<String, *> = kept
        override fun getString(key: String, other: String?) = kept[key] as String? ?: other

        @Suppress("UNCHECKED_CAST")
        override fun getStringSet(key: String, other: Set<String>?) = kept[key] as Set<String>? ?: other
        override fun getInt(key: String, other: Int) = kept[key] as Int? ?: other
        override fun getLong(key: String, other: Long) = kept[key] as Long? ?: other
        override fun getFloat(key: String, other: Float) = kept[key] as Float? ?: other
        override fun getBoolean(key: String, other: Boolean) = kept[key] as Boolean? ?: other
        override fun contains(key: String) = key in kept
        override fun registerOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun unregisterOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit

        override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
            private val next = HashMap(kept)

            private fun with(change: () -> Unit) = apply { change() }
            override fun putString(key: String, value: String?) = with { next[key] = value }
            override fun putStringSet(key: String, values: Set<String>?) = with { next[key] = values }
            override fun putInt(key: String, value: Int) = with { next[key] = value }
            override fun putLong(key: String, value: Long) = with { next[key] = value }
            override fun putFloat(key: String, value: Float) = with { next[key] = value }
            override fun putBoolean(key: String, value: Boolean) = with { next[key] = value }
            override fun remove(key: String) = with { next.remove(key) }
            override fun clear() = with { next.clear() }

            override fun commit(): Boolean {
                if (!refuses) {
                    kept.clear()
                    kept.putAll(next)
                }
                return !refuses
            }

            override fun apply() {
                commit()
            }
        }
    }
}
