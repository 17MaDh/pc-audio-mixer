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

/** Saved by name, so renaming one resets it for whoever uses it. */
enum class ThemeName { TrueBlack, Dark, Midnight, Ocean, Forest, Violet, Rose, Coffee, Neon, Light, Sand, Mint }

data class Settings(
    val theme: ThemeName = ThemeName.TrueBlack,
    /** Puts the device pickers above the app icons instead of at the bottom. */
    val devicesOnTop: Boolean = false,
    val keepScreenOn: Boolean = true,
    /** Zero turns dimming off. */
    val dimAfterMinutes: Int = 2,
    val pixelShift: Boolean = true,
)

/** Version 1.1 had two themes and saved only whether the black one was on. */
internal fun theme(name: String?, trueBlack: Boolean?): ThemeName =
    ThemeName.entries.find { it.name == name }
        ?: if (name == null && trueBlack == false) ThemeName.Dark else ThemeName.TrueBlack

private val Context.store: DataStore<Preferences> by preferencesDataStore("mixer")

class SettingsStore(private val context: Context) {
    val settings: Flow<Settings> = context.store.data.map { saved ->
        val defaults = Settings()
        Settings(
            theme = theme(saved[THEME], saved[TRUE_BLACK]),
            devicesOnTop = saved[DEVICES_ON_TOP] ?: defaults.devicesOnTop,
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
            it[THEME] = settings.theme.name
            it[DEVICES_ON_TOP] = settings.devicesOnTop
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
        val THEME = stringPreferencesKey("theme")
        val DEVICES_ON_TOP = booleanPreferencesKey("devices_on_top")

        /** What version 1.1 saved instead of a theme. */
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
