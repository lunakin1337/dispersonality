package ru.dispersonality.client

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Вход в Telegram: api_id, api_hash, номер, затем код из приложения.
 * Ключи берутся на my.telegram.org и остаются на телефоне — в коде и
 * репозитории их нет (AGENTS.md).
 */
@Composable
internal fun TelegramLoginScreen(
    apiId: String,
    onApiId: (String) -> Unit,
    apiHash: String,
    onApiHash: (String) -> Unit,
    phone: String,
    onPhone: (String) -> Unit,
    code: String,
    onCode: (String) -> Unit,
    stage: String,
    busy: Boolean,
    status: String,
    onRequestCode: () -> Unit,
    onSubmitCode: () -> Unit,
    onBack: () -> Unit,
) {
    val codeStage = stage == "code_sent" || stage == "code_needed"
    Column(Modifier.fillMaxSize().background(Bg)) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.s, vertical = Gap.s),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconAction(
                icon = Icons.AutoMirrored.Filled.ArrowBack,
                description = "Назад",
                onClick = onBack,
            )
            Text("Подключение Telegram", style = Type.title, color = Ink)
        }

        Column(
            modifier = Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState())
                .padding(horizontal = Gap.l),
            verticalArrangement = Arrangement.spacedBy(Gap.m),
        ) {
            Card {
                Text("Что понадобится", style = Type.title, color = Ink, fontSize = 15.sp)
                Text(
                    "api_id и api_hash со страницы my.telegram.org → API development tools. " +
                        "Они хранятся только на этом телефоне.",
                    style = Type.small,
                    color = Muted,
                )
            }

            OutlinedTextField(
                value = apiId,
                onValueChange = onApiId,
                label = { Text("api_id") },
                singleLine = true,
                enabled = !busy,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = apiHash,
                onValueChange = onApiHash,
                label = { Text("api_hash") },
                singleLine = true,
                enabled = !busy,
                visualTransformation = PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = phone,
                onValueChange = onPhone,
                label = { Text("Телефон") },
                placeholder = { Text("+7 900 000-00-00") },
                singleLine = true,
                enabled = !busy,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone),
                modifier = Modifier.fillMaxWidth(),
            )

            if (codeStage) {
                Text(
                    "Код пришёл в Telegram — служебным сообщением, не в SMS.",
                    style = Type.small,
                    color = Muted,
                )
                OutlinedTextField(
                    value = code,
                    onValueChange = onCode,
                    label = { Text("Код из Telegram") },
                    singleLine = true,
                    enabled = !busy,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            PrimaryButton(
                label = when {
                    busy -> "Подключаюсь…"
                    codeStage -> "Войти"
                    else -> "Получить код"
                },
                onClick = if (codeStage) onSubmitCode else onRequestCode,
                enabled = !busy && apiId.isNotBlank() && apiHash.isNotBlank() &&
                    phone.isNotBlank() && (!codeStage || code.isNotBlank()),
                modifier = Modifier.fillMaxWidth(),
            )

            if (status.isNotEmpty()) {
                Text(status, style = Type.small, color = Warn)
            }

            Text(
                "Пароль двухфакторной защиты этот экран пока не спрашивает: " +
                    "если он включён, вход остановится на шаге пароля.",
                style = Type.small,
                color = Muted,
            )

            TextButton(onClick = onBack, modifier = Modifier.fillMaxWidth()) {
                Text("Позже", color = Muted, fontSize = 14.sp)
            }
        }
    }
}
