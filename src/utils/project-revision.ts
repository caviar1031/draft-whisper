import type { Project } from "@/types/project"
import type { Sentence } from "@/types/sentence"

export function sameProjectContent(left: Project, right: Project): boolean {
  return JSON.stringify(comparableProject(left)) === JSON.stringify(comparableProject(right))
}

function comparableProject(project: Project) {
  return {
    apiConfigId: project.apiConfigId,
    mode: project.mode,
    outputFormat: project.outputFormat,
    voiceConfigs: project.voiceConfigs,
    sentences: project.sentences,
  }
}

function sameHistory(left: Sentence["audioHistory"], right: Sentence["audioHistory"]): boolean {
  if (left.length !== right.length) return false
  return left.every(
    (item, idx) =>
      item.audioPath === right[idx]?.audioPath && item.createdAt === right[idx]?.createdAt,
  )
}

function sameSentence(left: Sentence, right: Sentence): boolean {
  return (
    left.text === right.text &&
    left.styleInstruction === right.styleInstruction &&
    left.status === right.status &&
    left.audioPath === right.audioPath &&
    left.errorMessage === right.errorMessage &&
    sameHistory(left.audioHistory, right.audioHistory)
  )
}

function textEdited(base: Sentence | undefined, candidate: Sentence): boolean {
  if (!base) return true
  return base.text !== candidate.text || base.styleInstruction !== candidate.styleInstruction
}

function audioChanged(base: Sentence | undefined, candidate: Sentence): boolean {
  if (!base) return candidate.audioPath !== null || candidate.audioHistory.length > 0
  return (
    base.status !== candidate.status ||
    base.audioPath !== candidate.audioPath ||
    base.errorMessage !== candidate.errorMessage ||
    !sameHistory(base.audioHistory, candidate.audioHistory)
  )
}

/**
 * 3-way merge of local edits onto a newer shared project revision.
 * Preserves remote audio/edits where local did not touch a sentence, preserves
 * local audio generation/version switches/edits where remote did not advance
 * that sentence, and respects local deletions.
 */
export function mergeProjectRevision(base: Project, local: Project, remote: Project): Project {
  const baseById = new Map(base.sentences.map((sentence) => [sentence.id, sentence]))
  const localById = new Map(local.sentences.map((sentence) => [sentence.id, sentence]))
  const remoteIds = new Set(remote.sentences.map((sentence) => sentence.id))
  const userReordered =
    local.sentences.map((sentence) => sentence.id).join("\0") !==
    base.sentences.map((sentence) => sentence.id).join("\0")

  const mergedFromRemote: Sentence[] = []
  for (const remoteSentence of remote.sentences) {
    const baseSentence = baseById.get(remoteSentence.id)
    const localSentence = localById.get(remoteSentence.id)
    if (!localSentence) {
      // Respect local deletion when the remote side did not touch this sentence.
      if (baseSentence && sameSentence(baseSentence, remoteSentence)) {
        continue
      }
      mergedFromRemote.push(remoteSentence)
      continue
    }

    if (baseSentence && sameSentence(baseSentence, localSentence)) {
      mergedFromRemote.push(remoteSentence)
      continue
    }

    if (baseSentence && sameSentence(baseSentence, remoteSentence)) {
      mergedFromRemote.push(localSentence)
      continue
    }

    const localTextChanged = textEdited(baseSentence, localSentence)
    const remoteAudioUpdated = audioChanged(baseSentence, remoteSentence)
    const localAudioUpdated = audioChanged(baseSentence, localSentence)

    const textSource = localTextChanged ? localSentence : remoteSentence
    const audioSource =
      remoteAudioUpdated && !localAudioUpdated
        ? remoteSentence
        : localAudioUpdated && !remoteAudioUpdated
          ? localSentence
          : (remote.updatedAt ?? 0) >= (local.updatedAt ?? 0)
            ? remoteSentence
            : localSentence

    mergedFromRemote.push({
      id: remoteSentence.id,
      text: textSource.text,
      styleInstruction: textSource.styleInstruction,
      status: audioSource.status,
      audioPath: audioSource.audioPath,
      audioHistory: audioSource.audioHistory,
      duration: audioSource.duration,
      errorMessage: audioSource.errorMessage,
    })
  }

  const localOnly = local.sentences.filter((sentence) => {
    if (remoteIds.has(sentence.id)) return false
    const baseSentence = baseById.get(sentence.id)
    return !baseSentence || !sameSentence(baseSentence, sentence)
  })

  let sentences: Sentence[]
  if (userReordered) {
    const byId = new Map(
      [...mergedFromRemote, ...localOnly].map((sentence) => [sentence.id, sentence]),
    )
    sentences = local.sentences.flatMap((sentence) => {
      const merged = byId.get(sentence.id)
      return merged ? [merged] : []
    })
    for (const sentence of mergedFromRemote) {
      if (!localById.has(sentence.id)) sentences.push(sentence)
    }
  } else {
    sentences = [...mergedFromRemote, ...localOnly]
  }

  return {
    apiConfigId: local.apiConfigId !== base.apiConfigId ? local.apiConfigId : remote.apiConfigId,
    mode: local.mode !== base.mode ? local.mode : remote.mode,
    outputFormat:
      local.outputFormat !== base.outputFormat ? local.outputFormat : remote.outputFormat,
    voiceConfigs:
      JSON.stringify(local.voiceConfigs) === JSON.stringify(base.voiceConfigs)
        ? remote.voiceConfigs
        : local.voiceConfigs,
    sentences,
    revision: remote.revision,
    updatedAt: remote.updatedAt,
  }
}

export function isProjectRevisionConflict(error: unknown): boolean {
  return String(error).includes("Project revision conflict")
}
