import assert from "node:assert/strict"
import test from "node:test"
import type { Project } from "../src/types/project.ts"
import type { Sentence } from "../src/types/sentence.ts"
import { createDefaultProject } from "../src/utils/project-persistence.ts"
import { mergeProjectRevision } from "../src/utils/project-revision.ts"

function sentence(id: string, text: string, audioPath: string | null = null): Sentence {
  return {
    id,
    text,
    styleInstruction: "",
    status: audioPath ? "completed" : "pending",
    audioPath,
    audioHistory: audioPath ? [{ audioPath, createdAt: 1 }] : [],
    duration: null,
  }
}

function project(sentences: Sentence[], revision: number, updatedAt = revision): Project {
  return { ...createDefaultProject(), sentences, revision, updatedAt }
}

test("a stale local snapshot keeps an agent audio version on sentences the user did not edit", () => {
  const base = project([sentence("001", "Hello"), sentence("002", "World")], 4)
  const local = project([sentence("001", "Hello"), sentence("002", "World, edited")], 4)
  const remote = project([sentence("001", "Hello", "/audio/cli.wav"), sentence("002", "World")], 5)

  const merged = mergeProjectRevision(base, local, remote)

  assert.equal(merged.sentences[0]?.audioPath, "/audio/cli.wav")
  assert.equal(merged.sentences[1]?.text, "World, edited")
  assert.equal(merged.revision, 5)
})

test("an unedited local snapshot adopts the remote project instead of restoring old text", () => {
  const base = project([sentence("001", "Hello")], 2)
  const remote = project([sentence("001", "Hello from CLI", "/audio/cli.wav")], 3)

  const merged = mergeProjectRevision(base, base, remote)

  assert.equal(merged.sentences[0]?.text, "Hello from CLI")
  assert.equal(merged.sentences[0]?.audioPath, "/audio/cli.wav")
})

test("local desktop audio generation and version switches are not wiped by an older remote snapshot", () => {
  const v1 = { audioPath: "/audio/v1.wav", createdAt: 1 }
  const v2 = { audioPath: "/audio/v2.wav", createdAt: 2 }
  const base = project(
    [
      {
        ...sentence("001", "Hello", "/audio/v2.wav"),
        audioHistory: [v1, v2],
      },
      sentence("002", "World"),
    ],
    4,
    100,
  )
  const local = project(
    [
      {
        ...sentence("001", "Hello", "/audio/v1.wav"),
        audioHistory: [v1, v2],
      },
      sentence("002", "World", "/audio/desktop.wav"),
    ],
    4,
    200,
  )
  const remote = project(
    [
      {
        ...sentence("001", "Hello", "/audio/v2.wav"),
        audioHistory: [v1, v2],
      },
      sentence("002", "World"),
      sentence("003", "Added by CLI"),
    ],
    5,
    150,
  )

  const merged = mergeProjectRevision(base, local, remote)

  assert.equal(merged.sentences[0]?.audioPath, "/audio/v1.wav")
  assert.equal(merged.sentences[1]?.audioPath, "/audio/desktop.wav")
  assert.equal(merged.sentences[1]?.status, "completed")
  assert.equal(merged.sentences[2]?.id, "003")
})

test("local sentence deletions are not resurrected when remote did not touch that sentence", () => {
  const base = project([sentence("001", "Keep"), sentence("002", "Delete me")], 1)
  const local = project([sentence("001", "Keep")], 1)
  const remote = project(
    [sentence("001", "Keep", "/audio/cli.wav"), sentence("002", "Delete me")],
    2,
  )

  const merged = mergeProjectRevision(base, local, remote)

  assert.deepEqual(
    merged.sentences.map((s) => s.id),
    ["001"],
  )
  assert.equal(merged.sentences[0]?.audioPath, "/audio/cli.wav")
})
