package com.pcaudiomixer.ui.connect

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.pcaudiomixer.MixerViewModel
import com.pcaudiomixer.R
import com.pcaudiomixer.net.DEFAULT_PORT
import com.pcaudiomixer.net.PairLink
import com.pcaudiomixer.net.PairResult
import com.pcaudiomixer.net.isPairingCode
import com.pcaudiomixer.net.toPort
import kotlinx.coroutines.launch

/**
 * A scanned [link] only fills in the form. Any web page can open such a link,
 * so connecting always takes a tap here.
 */
@Composable
fun PairScreen(model: MixerViewModel, link: PairLink?, refused: Boolean, onCancel: (() -> Unit)?) {
    val found by remember(model) { model.findPcs() }.collectAsStateWithLifecycle(emptyList())
    var host by rememberSaveable(link) { mutableStateOf(link?.host.orEmpty()) }
    var port by rememberSaveable(link) { mutableStateOf((link?.port ?: DEFAULT_PORT).toString()) }
    var code by rememberSaveable(link) { mutableStateOf(link?.code.orEmpty()) }
    var problem by remember(link) { mutableStateOf<Int?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    // With a single PC on the network there is nothing to choose.
    val only = found.singleOrNull()
    val shownHost = host.ifEmpty { only?.host.orEmpty() }
    val shownPort = if (host.isEmpty() && only != null) only.port.toString() else port
    val ready = !busy && shownHost.isNotBlank() && shownPort.toPort() != null && code.isPairingCode()

    fun connect() {
        if (!ready) return
        busy = true
        problem = null
        scope.launch {
            problem = when (model.pair(shownHost.trim(), shownPort.toPort() ?: DEFAULT_PORT, code)) {
                is PairResult.Paired -> null
                PairResult.WrongCode -> R.string.wrong_code
                PairResult.Closed -> R.string.code_closed
                PairResult.Unreachable -> R.string.unreachable
                PairResult.BadAddress -> R.string.bad_address
            }
            busy = false
        }
    }

    Row(
        Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 48.dp, vertical = 32.dp),
        horizontalArrangement = Arrangement.spacedBy(64.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text(stringResource(R.string.pair_title), style = MaterialTheme.typography.headlineMedium)
            if (refused) Text(stringResource(R.string.pair_again), color = MaterialTheme.colorScheme.primary)
            Step(1, R.string.pair_step_1)
            Step(2, R.string.pair_step_2)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(stringResource(R.string.found_pcs), style = MaterialTheme.typography.titleMedium)
            if (found.isEmpty()) {
                Text(stringResource(R.string.searching), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            found.forEach { pc ->
                FilterChip(
                    selected = pc.host == shownHost && pc.port == shownPort.toPort(),
                    onClick = {
                        host = pc.host
                        port = pc.port.toString()
                    },
                    label = { Text(pc.name) },
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Field(shownHost, R.string.address, KeyboardType.Uri, Modifier.weight(1f)) {
                    // Keep the port that was on screen with the edited address.
                    port = shownPort
                    host = it
                }
                Field(shownPort, R.string.port, KeyboardType.Number, Modifier.width(110.dp)) {
                    host = shownHost
                    port = it.filter(Char::isDigit).take(5)
                }
            }
            Field(code, R.string.code, KeyboardType.Number, Modifier.fillMaxWidth(), onDone = ::connect) {
                code = it.filter { char -> char in '0'..'9' }.take(6)
            }
            problem?.let { Text(stringResource(it), color = MaterialTheme.colorScheme.error) }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button(::connect, enabled = ready) { Text(stringResource(R.string.connect)) }
                if (onCancel != null) TextButton(onCancel) { Text(stringResource(R.string.cancel)) }
            }
        }
    }
}

@Composable
private fun Step(number: Int, text: Int) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("$number", style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.primary)
        Text(stringResource(text), style = MaterialTheme.typography.bodyLarge)
    }
}

@Composable
private fun Field(
    value: String,
    label: Int,
    keyboard: KeyboardType,
    modifier: Modifier,
    onDone: (() -> Unit)? = null,
    onChange: (String) -> Unit,
) = OutlinedTextField(
    value,
    onChange,
    modifier,
    label = { Text(stringResource(label)) },
    singleLine = true,
    keyboardOptions = KeyboardOptions(
        keyboardType = keyboard,
        imeAction = if (onDone != null) ImeAction.Done else ImeAction.Next,
    ),
    keyboardActions = KeyboardActions(onDone = onDone?.let { done -> { done() } }),
)
