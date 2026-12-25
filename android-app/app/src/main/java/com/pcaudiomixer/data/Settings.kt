package com.pcaudiomixer.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import com.pcaudiomixer.net.PairedPc
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

data class Settings(
    val trueBlack: Boolean = true,
    val keepScreenOn: Boolean = true,
    /** Zero turns dimming off. */
    val dimAfterMinutes: Int = 2,
    val pixelShift: Boolean = true,
)

private val Context.store: DataStore<Preferences> by preferencesDataStore("mixer")

class SettingsStore(private val context: Context) {
    val settings: Flow<Settings> = context.store.data.map { saved ->
        val defaults = Settings()
        Settings(
            trueBlack = saved[TRUE_BLACK] ?: defaults.trueBlack,
            keepScreenOn = saved[KEEP_ON] ?: defaults.keepScreenOn,
            dimAfterMinutes = saved[DIM_AFTER] ?: defaults.dimAfterMinutes,
            pixelShift = saved[PIXEL_SHIFT] ?: defaults.pixelShift,
        )
    }.distinctUntilChanged()

    /** Null until a PC has been paired. */
    val pairedPc: Flow<PairedPc?> = context.store.data.map { saved ->
        PairedPc(
            serverId = saved[SERVER_ID] ?: return@map null,
            name = saved[SERVER_NAME].orEmpty(),
            host = saved[HOST] ?: return@map null,
            port = saved[PORT] ?: return@map null,
            token = saved[TOKEN] ?: return@map null,
        )
    }.distinctUntilChanged()

    suspend fun save(settings: Settings) {
        context.store.edit {
            it[TRUE_BLACK] = settings.trueBlack
            it[KEEP_ON] = settings.keepScreenOn
            it[DIM_AFTER] = settings.dimAfterMinutes
            it[PIXEL_SHIFT] = settings.pixelShift
        }
    }

    suspend fun savePc(pc: PairedPc) {
        context.store.edit {
            it[SERVER_ID] = pc.serverId
            it[SERVER_NAME] = pc.name
            it[HOST] = pc.host
            it[PORT] = pc.port
            it[TOKEN] = pc.token
        }
    }

    suspend fun forgetPc() {
        context.store.edit { saved -> listOf(SERVER_ID, SERVER_NAME, HOST, PORT, TOKEN).forEach { saved -= it } }
    }

    private companion object {
        val TRUE_BLACK = booleanPreferencesKey("true_black")
        val KEEP_ON = booleanPreferencesKey("keep_screen_on")
        val DIM_AFTER = intPreferencesKey("dim_after_minutes")
        val PIXEL_SHIFT = booleanPreferencesKey("pixel_shift")
        val SERVER_ID = stringPreferencesKey("server_id")
        val SERVER_NAME = stringPreferencesKey("server_name")
        val HOST = stringPreferencesKey("host")
        val PORT = intPreferencesKey("port")
        val TOKEN = stringPreferencesKey("token")
    }
}
