# bb

[![CI](https://github.com/azyu/bb-cli/actions/workflows/ci.yml/badge.svg)](https://github.com/azyu/bb-cli/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/azyu/bb-cli)](https://github.com/azyu/bb-cli/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

[English](README.MD) | [한국어](README.ko-kr.MD)

> Rust로 만든 `gh` 스타일 Bitbucket Cloud CLI입니다. 사람과 AI 에이전트 모두 쓰기 편하게 만들었습니다.

## 특징

- 저장소, 프로젝트, SSH 공개 키, 배포 키, 웹훅, 브랜치, 태그, 워크스페이스 스니펫, PR, 파이프라인, 배포 이력과 환경, 커밋 이력·비교·리뷰·리포트·상태, raw API 호출을 `gh` 스타일 명령 그룹으로 묶어 제공
- 로컬 Bitbucket 저장소의 `remote.origin.url`에서 워크스페이스와 저장소 자동 추론
- 터미널에서 읽기 편한 텍스트·테이블 출력과 자동화·에이전트용 JSON 출력 지원
- bash, zsh, fish, PowerShell 자동완성 스크립트 생성
- Linux, macOS, Windows용 미리 빌드된 바이너리 배포

## 설치

### Homebrew

```bash
brew install azyu/tap/bb
```

### 미리 빌드된 바이너리

[GitHub Releases](https://github.com/azyu/bb-cli/releases/latest)에서 사용 중인 플랫폼에 맞는 아카이브를 다운로드하세요.

| 플랫폼 | 파일 |
|--------|------|
| Linux amd64 | `bb_0.x.y_linux_amd64.tar.gz` |
| Linux arm64 | `bb_0.x.y_linux_arm64.tar.gz` |
| macOS arm64 | `bb_0.x.y_macos_arm64.tar.gz` |
| Windows x64 | `bb_0.x.y_windows_x64.zip` |
| Windows arm64 | `bb_0.x.y_windows_arm64.zip` |

v0.7.0의 Linux 바이너리에는 glibc 2.39 이상이 필요합니다. v0.7.0 이후 릴리스에는 glibc 2.34 이상이 필요합니다. Ubuntu 22.04와 Debian 12는 v0.7.0 이후 릴리스의 조건을 충족합니다. 설치된 버전은 `ldd --version`으로 확인하세요.

### 소스에서 빌드

Rust 1.93 이상이 필요합니다.

```bash
make install
```

## 빠른 시작

### 1. 인증

```bash
printf '%s\n' "$BITBUCKET_TOKEN" | bb auth login --username "<atlassian-email>" --with-token
```

위 예시에서는 개인 API 토큰을 표준 입력으로 전달합니다. Basic 인증에는 Atlassian 계정 이메일을 사용합니다. Bearer 인증을 쓰려면 `--username`을 생략하세요. `BITBUCKET_USERNAME` 환경변수도 해제하세요.

환경변수로 로그인하려면 `BITBUCKET_TOKEN`을 설정하세요. `BITBUCKET_USERNAME`은 Basic 인증을 쓸 때만 설정하세요. 그런 다음 `bb auth login`을 실행하세요.

### 2. 활성 프로필 확인

```bash
bb auth status           # 네트워크 요청 없이 로컬 설정 확인
bb auth status --verify  # Bitbucket에서 현재 사용자 조회
```

`--verify`를 지정하면 프로필에 설정된 API로 [`GET /user`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-users/#api-user-get)를 1회 요청합니다. 성공하면 현재 사용자 조회 권한을 확인할 수 있습니다. 저장소 권한은 별도로 확인해야 합니다.

HTTP 401은 Bitbucket이 인증을 거부했다는 뜻입니다. 저장소, 프로젝트, 워크스페이스 액세스 토큰을 사용해도 같은 응답을 받습니다. [`GET /user`가 이 토큰들을 지원하지 않기 때문입니다](https://jira.atlassian.com/browse/BCLOUD-23528). 이 토큰들은 해당 리소스에 계속 사용할 수 있습니다. HTTP 403이면 토큰 유형과 권한을 확인하세요. API 토큰에는 `read:user:bitbucket` 권한이 필요합니다. OAuth에는 `account` 권한이 필요합니다.

> [!TIP]
> 계정이 여러 개라면 프로필 이름을 붙여 저장해 두세요. 기본 프로필을 바꾸거나 특정 명령에만 다른 프로필을 적용할 수 있습니다.
> ```bash
> printf '%s\n' "$WORK_TOKEN" | bb auth login --profile work --username "<업무-이메일>" --with-token
> printf '%s\n' "$PERSONAL_TOKEN" | bb auth login --profile personal --username "<개인-이메일>" --with-token
>
> bb auth list                   # 저장된 프로필 목록 (활성 프로필은 * 표시)
> bb auth list --output json     # 같은 내용을 JSON으로 출력
> bb auth switch --profile work  # 토큰을 다시 입력하지 않고 활성 프로필 변경
> bb pr list --profile personal  # 이 명령에만 적용 (활성 프로필은 유지)
> bb --profile personal pr list  # 같은 동작 (--profile은 서브커맨드 앞뒤 어디든 가능)
> ```
>
> `bb auth list`는 인증 정보를 노출할 수 있는 이름, 사용자 이름, 기본 URL을 `[redacted]`로 표시합니다.

### 3. 자주 쓰는 명령 실행

SSH 주소는 `bitbucket.org`, `ssh.bitbucket.org`, `altssh.bitbucket.org`를 지원합니다. HTTPS 주소는 `bitbucket.org`를 지원합니다.

로컬 Bitbucket 저장소 안에서 실행하면 `bb`가 `remote.origin.url`을 읽어 `--workspace`와 `--repo`를 자동으로 추론합니다.
`repo`, `branch`, `tag`, `pr`, `pipeline`, `deployment`, `commit` 명령에서 저장소 1개를 직접 지정하려면 `-R <workspace>/<repo>`를 쓰세요. `-R`은 `--workspace`나 `--repo`와 함께 쓸 수 없습니다. `repo list`와 `snippet`에는 `--workspace`를 쓰세요. `bb api`에서는 엔드포인트 경로에 저장소를 지정하세요.

```bash
bb pr list
bb pr comments 123
bb pr comments 123 --comment-id 456 --output json
bb pr comment 123 --path src/lib.rs --to 17 --content "이 검사가 필요한지 확인해 주세요."
bb pr comment 123 --content "답글 내용" --parent 456
bb pr comment-update 123 --comment-id 456 --content "수정된 댓글"
bb pr comment-resolve 123 --comment-id 456
bb pr task create 123 --comment-id 456 --content "빈 입력 테스트 추가"
bb pr task list 123 --all
bb pr task update 123 --task-id 789 --state RESOLVED
bb pr create --title "My PR" --source feature --destination main
bb pr create -R acme/widgets --source-repo acme/widgets-fork --title "Add widgets" --source feature/widgets --destination main --draft --reviewer 504c3b62-8120-4f0c-a7bc-87800b9d6f70
bb api --method POST --input ./body.json repositories/acme/widgets/pullrequests/123/comments
bb pipeline list
bb pipeline list --status FAILED --trigger-type MANUAL --limit 5
bb pipeline get --uuid "{pipeline-uuid}"
bb pipeline get --build 123
bb pipeline log --build 123 --step "{step-uuid}"
bb pipeline stop 123
bb commit report list --commit 110daa97
bb commit report delete --commit 110daa97 --id mysystem-001
bb commit status list --commit 110daa97
bb commit status create --commit 110daa97 --key ci-build --state SUCCESSFUL --url https://ci.example.com/builds/123
```

#### 저장소와 포크

새 저장소와 포크는 기본으로 비공개입니다. 누구나 읽을 수 있도록 공개하려면 `--public`을 추가하세요. `repo create`에서는 워크스페이스와 저장소를 모두 지정하세요. `repo update`는 먼저 저장소가 있는지 확인합니다. 지정한 항목만 변경합니다.

```bash
bb repo list --workspace acme
bb repo create -R acme/widgets --project-key APP
bb repo get -R acme/widgets --output json
bb repo update -R acme/widgets --description "Widget library"
bb repo fork create -R acme/widgets --name widgets-fork
bb repo fork list -R acme/widgets --all
```

2026년 7월 1일부터 [새 포크는 원본과 같은 워크스페이스에만 만들 수 있습니다](https://support.atlassian.com/bitbucket-cloud/docs/fork-a-repository/). `-R`로 원본을 지정하세요. `--name`에는 원본과 다른 슬러그를 입력하세요.

주의: `bb repo delete`로 삭제한 저장소는 복구할 수 없습니다. Git에서 삭제 대상을 추론하지 않습니다. `-R acme/obsolete`처럼 대상을 직접 지정하세요. `--confirm acme/obsolete`에 같은 값을 입력하면 추가 확인 없이 삭제합니다.

#### 워크스페이스 프로젝트

`bb project list`에서 프로젝트 키를 확인하세요. `--workspace`를 생략하면 로컬 Bitbucket 저장소의 `origin`에서 워크스페이스를 찾습니다. 저장소 슬러그를 프로젝트 키로 사용하지 않습니다. 목록은 기본으로 첫 페이지만 표시합니다. 전체 목록은 `--all`로 조회하세요.

```bash
bb project list --workspace acme --all
bb project create --workspace acme --key APP --name Apps
bb project get APP --workspace acme --output json
bb project update APP --workspace acme --description "Mobile apps"
```

새 프로젝트는 기본으로 비공개입니다. 공개하려면 `--public`을 추가하세요. 수정할 때 생략한 설정은 그대로 유지합니다. 수정 요청에 HTTP 201이 반환되면 Bitbucket이 프로젝트를 새로 만든 것입니다. 다시 시도하기 전에 프로젝트를 확인하세요.

주의: 삭제한 프로젝트는 복구할 수 없습니다. 저장소가 없는 프로젝트만 삭제할 수 있습니다. `bb project delete OLD --workspace acme --confirm acme/OLD`처럼 워크스페이스와 키를 정확히 입력하면 추가 확인 없이 삭제합니다.

#### 직접 부여한 권한

관리자의 개인 API 토큰을 사용하세요. 로컬 저장소에서도 대상 저장소나 프로젝트를 직접 지정하세요. 목록을 조회할 때는 `--users`나 `--groups` 중 하나를 선택하세요. 사용자 1명의 권한을 조회하거나 변경할 때는 `--user`에 Atlassian 계정 ID 또는 중괄호로 감싼 UUID를 입력하세요. 그룹은 `--group`에 그룹 슬러그를 입력하세요. admin.atlassian.com에서 사용자를 관리하는 워크스페이스에서는 중괄호를 뺀 그룹 UUID가 슬러그입니다.

계정 ID는 대소문자를 구분합니다. 사용자명은 지원하지 않습니다. 계정 ID에 콜론이 없으면 `set`과 `remove`가 권한을 변경하기 전에 권한을 조회해 ID를 확인합니다. 이때 `read:repository:bitbucket`이나 `read:project:bitbucket` 범위가 필요합니다. ID를 확인할 수 없으면 중괄호로 감싼 사용자 UUID를 입력하세요.

```bash
bb repo permission list -R acme/widgets --users --all --output json
bb repo permission get -R acme/widgets --group devs
bb project permission set --workspace acme --key APP --group devs --permission create-repo
bb project permission remove --workspace acme --key APP --group devs --confirm project/acme/APP/group/devs
```

`set`에는 `read`, `write`, `admin`을 사용할 수 있습니다. 프로젝트에는 `create-repo`도 지정할 수 있습니다. 조회 결과가 `none`이면 직접 부여한 권한이 없습니다. 권한을 회수하려면 `--confirm`에 전체 대상을 다시 입력하세요. 추가 확인 없이 직접 부여한 권한을 회수합니다. 상속한 권한은 그대로 남을 수 있습니다.

#### 사용자 SSH 공개 키와 배포 키

명령을 실행할 때마다 사용자, 저장소, 프로젝트 중 하나를 지정하세요. 사용자 키를 관리하려면 `--user`에 Atlassian 계정 ID 또는 중괄호로 감싼 계정 UUID를 입력하세요. 키 하나를 지정할 때는 `list`에서 확인한 사용자 키 UUID나 배포 키 ID를 사용하세요.

`--input FILE`로 파일을 지정하거나 `--input -`로 표준 입력에서 OpenSSH 공개 키 한 줄을 읽습니다. 개인 키는 입력하지 마세요. JSON 출력에는 공개 키가 포함될 수 있습니다.

```bash
bb ssh-key list --user 557058:abc123 --all
bb ssh-key add --user 557058:abc123 --input laptop.pub --label Laptop
cat build.pub | bb repo deploy-key add -R acme/widgets --input - --label CI
bb repo deploy-key update 25 -R acme/widgets --comment "Build runner"
bb project deploy-key list --workspace acme --key APP --output json
bb repo deploy-key delete 25 -R acme/widgets --confirm repo/acme/widgets/25
```

사용자 키는 `--label`로 이름을 바꿀 수 있습니다. 저장소 배포 키는 `--comment`로 주석도 수정할 수 있습니다. 주석을 지우려면 `--comment ""`를 입력하세요. 프로젝트 배포 키는 수정할 수 없습니다. 삭제할 때는 대상을 다시 묻지 않으므로 소유자와 키 ID를 확인한 뒤 `--confirm`에 그대로 입력하세요.

#### 브랜치와 태그

`bb branch`와 `bb tag`로 Bitbucket Cloud의 브랜치와 태그를 관리합니다. `-R <workspace>/<repo>`로 저장소를 지정하세요. 생략하면 로컬 Bitbucket 저장소의 `origin`을 사용합니다. 목록은 기본으로 첫 페이지만 표시합니다.

```bash
bb branch list -R acme/widgets --all
bb branch get feature/one --output json
bb branch create feature/one --target main
bb tag list --sort name
bb tag create v1.0 --target 1234abcd --message "Release 1.0"
bb tag get v1.0
```

이름에 `/`, `#`, `%`가 있어도 Bitbucket에 표시된 그대로 입력하세요. `create`는 `;`가 있는 이름을 거부합니다. Bitbucket API로는 그런 이름을 조회하거나 삭제할 수 없기 때문입니다. 짧은 해시는 여러 커밋과 일치할 수 있습니다. 브랜치나 태그를 만들 때는 가급적 전체 커밋 해시를 쓰세요. `bb branch delete <NAME>`과 `bb tag delete <NAME>`은 확인 없이 삭제합니다. 브랜치와 태그에 같은 이름을 쓸 수 있습니다. 삭제 전에 저장소와 대상 종류를 확인하세요.

#### 저장소와 워크스페이스 웹훅

웹훅 명령은 Git에서 대상을 추론하지 않습니다. 저장소 1개를 지정할 때는 `-R acme/widgets` 또는 `--workspace acme --repo widgets`를 쓰세요. `--workspace acme`만 지정하면 워크스페이스 전체에 적용됩니다. 워크스페이스 웹훅은 워크스페이스 소유자만 등록할 수 있습니다.

```bash
bb webhook list -R acme/widgets --all
bb webhook list --workspace acme --output json
bb webhook create -R acme/widgets --url https://example.org/hooks --description Builds --active false --event repo:push --event pullrequest:created
bb webhook get d40eb921-2a54-46c9-a7b4-5678abcdef01 -R acme/widgets
bb webhook update d40eb921-2a54-46c9-a7b4-5678abcdef01 -R acme/widgets --active false
```

`list`에서 웹훅 UUID를 확인하세요. 등록할 때는 `--active true` 또는 `--active false`로 활성화 여부를 지정하세요. 새 웹훅에는 서명 키가 없습니다. 명령 인자에 비밀값을 넣지 마세요. 텍스트와 JSON 출력에서 콜백 URL과 서명 키를 숨깁니다.

웹훅을 수정할 때 생략한 설정과 기존 서명 키는 유지됩니다. 이벤트 목록을 교체하려면 구독할 이벤트마다 `--event`를 지정하세요. 삭제할 때는 `--confirm WORKSPACE/REPO/UUID` 또는 `--confirm WORKSPACE/UUID`로 대상과 UUID를 다시 입력하세요. 추가 확인 없이 삭제합니다.

#### 커밋 이력 조회와 리비전 비교

`bb commit list`는 모든 브랜치와 태그의 커밋을 조회합니다. 특정 커밋부터 조회하려면 `--revision`에 해시나 브랜치 이름, 태그 이름을 지정하세요. `feature/widgets`처럼 이름을 그대로 입력하세요. `list`와 `diffstat`은 기본으로 첫 페이지만 표시합니다. 최대 N개만 보려면 `--limit N`을 쓰세요. 모든 페이지를 보려면 `--all`을 쓰세요.

```bash
bb commit list --revision feature/widgets --limit 10
bb commit get 110daa97 --output json
bb commit diffstat 3a8b42..9ff173 --all
bb commit diff 3a8b42..9ff173 --topic false > changes.diff
bb commit patch 3a8b42..9ff173 > changes.patch
```

Bitbucket Cloud는 `SOURCE..DESTINATION` 순서로 비교합니다. `git diff`와 순서가 반대입니다. 위 예시에서는 `3a8b42`의 변경 사항을 확인합니다. `diff`와 `diffstat`에서 `--topic true`를 쓰면 소스 커밋과 공통 조상을 비교합니다. `--topic false`를 쓰면 소스 커밋과 대상 커밋을 직접 비교합니다. 리비전을 1개만 지정하면 첫 번째 부모 커밋과 비교합니다. `patch`에 리비전 2개를 지정하면 소스 쪽 커밋별로 패치를 출력합니다. `diff`와 `patch`의 원본 바이트를 저장하려면 출력을 파일로 리디렉션하세요.

#### 커밋 리뷰

PR 없이 커밋을 검토하려면 `--commit`에 16진수 커밋 해시를 지정하세요. 첫 페이지에는 오래된 댓글부터 표시됩니다. 댓글을 조회하거나 수정할 때는 `--all`로 전체 목록에서 댓글 ID를 찾으세요. 답글을 쓸 때도 원래 댓글의 ID가 필요합니다.

```bash
bb commit comment list --commit 110daa97 --all
bb commit comment get --commit 110daa97 --comment-id 7
bb commit comment create --commit 110daa97 --parent 7 --content "테스트를 추가했습니다."
bb commit comment update --commit 110daa97 --comment-id 8 --input ./review.md
bb commit approve --commit 110daa97
```

새 댓글을 쓰려면 `--parent`를 생략하세요. `--input -`는 stdin에서 UTF-8 텍스트를 읽습니다. 마지막 줄바꿈도 그대로 전송합니다. 댓글 작성과 수정에 성공하면 HTTP 201 응답의 본문이 비어 있을 수 있습니다. 이때 `--output json`은 `ok: true`와 `location`을 표시합니다. 링크가 없으면 `location`은 `null`입니다. 쓰기 요청을 다시 보내기 전에 커밋을 확인하세요.

`bb commit comment delete`는 `--comment-id`로 지정한 댓글을 확인 없이 삭제합니다. `bb commit unapprove`는 본인의 커밋 승인을 취소합니다. PR 승인에는 영향을 주지 않습니다. 댓글이나 승인을 쓸 때는 가급적 40자 해시를 쓰세요. 더 짧은 해시를 쓰면 CLI가 먼저 커밋을 조회합니다. 해시 대신 브랜치 이름과 일치하면 쓰지 않고 멈춥니다.

#### Code Insights 리포트에 주석 추가

`--commit`과 `--id`로 기존 리포트를 선택하세요. 주석 1개를 지정할 때는 `--annotation-id`를 쓰세요. 다음 예시는 `src/lib.rs`의 42번째 줄에 주석을 추가합니다.

```bash
printf '%s\n' '{"annotation_type":"BUG","summary":"반환값을 확인하세요","path":"src/lib.rs","line":42}' | bb commit report annotation put --commit 110daa97 --id lint --annotation-id lint-42 --input -
bb commit report annotation list --commit 110daa97 --id lint --all
bb commit report annotation get --commit 110daa97 --id lint --annotation-id lint-42 --output json
bb commit report annotation bulk --commit 110daa97 --id lint --input ./findings.json
```

`bulk`에는 객체 1~100개를 담은 JSON 배열을 전달하세요. 객체마다 `annotation_type`과 `summary`가 필요합니다. `external_id`는 객체마다 다른 값을 지정하세요. 파일 전체에 주석을 달려면 `line`을 생략하세요. 리포트 전체에 주석을 달려면 `path`와 `line`을 모두 생략하세요. `annotation delete`는 선택한 주석만 삭제합니다.

#### 특정 커밋의 파이프라인 조회

`bb pipeline list --commit`에는 40자리 16진수 해시를 지정하세요. CLI는 첫 페이지에 파이프라인 100개를 요청하고 로컬에서 대소문자를 구분하지 않고 해시를 비교합니다. Bitbucket은 일부 오래된 파이프라인의 해시를 12자리만 저장했습니다. 저장된 해시가 짧으면 앞부분만 비교합니다. 기본으로 일치하는 파이프라인을 최대 10개까지 표시합니다. 일치하는 파이프라인이 10개보다 적으면 모든 페이지를 조회합니다. 최신 파이프라인만 보려면 `--limit 1`을 쓰세요. 최대 N개만 보려면 `--limit N`을 쓰세요. 모두 보려면 `--all`을 쓰세요.

```bash
bb pipeline list --commit "$(git rev-parse HEAD)" --limit 5 --output json --json-fields build_number,state
```

`--commit`과 함께 `--fields`를 쓸 때는 `next`와 함께 `values`, `values.target`, `values.target.commit`, `values.target.commit.hash` 중 하나 이상을 지정하세요. `-`, `+`, `*`가 들어간 항목은 쓸 수 없습니다. `values.build_number`처럼 하위 필드를 함께 지정해 상위 객체에서 해시가 빠지면 CLI가 해시를 추가로 요청합니다. 필터링 후 JSON에 표시할 필드는 `--json-fields`로 선택하세요.

#### 파이프라인 단계 조회와 재개

`steps`로 단계 UUID를 확인하세요. 실패한 테스트 케이스의 UUID는 `test-cases --all`로 찾을 수 있습니다.

```bash
bb pipeline steps 123
bb pipeline step get 123 --step "{step-uuid}"
bb pipeline step test-report 123 --step "{step-uuid}"
bb pipeline step test-cases 123 --step "{step-uuid}" --all
bb pipeline step test-case-reasons 123 --step "{step-uuid}" --test-case "{case-uuid}"
```

첫 번째 명령은 단계 로그의 처음 4096바이트를 읽습니다. 두 번째 명령은 서비스 로그의 마지막 4096바이트를 읽습니다. 전체 로그를 읽으려면 `--range`를 생략하세요.

```bash
bb pipeline log 123 --step "{step-uuid}" --range 0-4095
bb pipeline log 123 --step "{step-uuid}" --log-uuid "{service-uuid}" --range=-4096
```

`PENDING` 상태에서 `PAUSED` 또는 `HALTED`로 표시된 단계는 `bb pipeline step start 123 --step "{step-uuid}"`로 재개를 요청하세요. HTTP 202는 Bitbucket이 요청을 접수했다는 뜻입니다. 진행 상황은 `step get`으로 확인하세요.

#### 파이프라인 러너 관리

러너 명령은 Git에서 대상을 추론하지 않습니다. 저장소를 지정할 때는 `-R acme/widgets` 또는 `--workspace acme --repo widgets`를 쓰세요. 워크스페이스에서 공유하는 러너를 관리할 때는 `--workspace acme`만 쓰세요.

```bash
bb pipeline runner list --workspace acme --all --output json
bb pipeline runner list -R acme/widgets --all
bb pipeline runner get b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets
bb pipeline runner create -R acme/widgets --name Builder --label self.hosted --label linux --credentials-file builder.json
bb pipeline runner update b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets --name Builder2
```

`runner create --name NAME`은 러너를 생성합니다. Bitbucket은 러너의 자격 증명을 한 번만 반환합니다. `--credentials-file PATH`를 지정하면 러너 UUID와 OAuth 클라이언트를 새 JSON 파일에 저장합니다. 이 파일은 본인만 읽을 수 있습니다. Windows에서는 파일이 디렉터리의 접근 규칙을 따릅니다. 플래그를 생략하면 CLI가 자격 증명을 버립니다. 따라서 이 러너는 설치할 수 없습니다. 러너를 설치하려면 워크스페이스 UUID도 필요합니다. 저장소 러너에는 저장소 UUID도 필요합니다. `bb api repositories/acme/widgets --fields uuid,workspace.uuid`로 두 값을 확인하세요.

라벨마다 `--label`을 한 번씩 쓰세요. 영문 소문자, 숫자, 점으로 구성한 사용자 지정 라벨을 최대 10개까지 추가할 수 있습니다. 수정할 때 라벨을 지정하면 사용자 지정 라벨 전체를 교체합니다. 시스템 라벨은 유지합니다. 플랫폼 라벨은 1개만 지정할 수 있습니다. 새 플랫폼 라벨을 지정하면 기존 플랫폼 라벨을 교체합니다. `--label`을 생략하면 모든 라벨을 유지합니다.

러너를 삭제할 때는 `list`에서 확인한 UUID를 쓰세요. `--confirm WORKSPACE/REPO/UUID` 또는 `--confirm WORKSPACE/UUID`에 대상과 UUID를 그대로 다시 입력하세요. 추가 확인 없이 삭제합니다.

#### 파이프라인 실행

브랜치나 태그를 지정하세요. 특정 커밋에서 실행하려면 `--commit`을 추가하세요. 브랜치나 태그 없이 커밋만 지정할 때는 사용자 지정 파이프라인 이름이 필요합니다. PR에서는 소스 브랜치와 대상 브랜치의 이름과 커밋 해시를 각각 지정하세요.

```bash
bb pipeline run --tag v1.0
bb pipeline run --branch main --commit ce5b743
bb pipeline run --commit a3c4e02 --custom build
bb pipeline run --pr 3 --source topic --commit 1a372fc --destination main --destination-commit 9f848b7
bb pipeline run --branch main --custom build --variables variables.json
```

사용자 지정 파이프라인의 변수는 `[{"key":"REGION","value":"west"}]` 같은 JSON 배열로 넘기세요. stdin에서 읽으려면 `--variables -`를 쓰세요. 비밀 값에는 `"secured":true`를 지정하세요. 변수를 넘기면 CLI는 파이프라인 UUID, 빌드 번호, 상태만 출력합니다.

커밋 전에 파이프라인을 시험하려면 `--yaml`로 파일을 지정하세요. 기존 브랜치에 쓰기 권한이 있어야 합니다. Bitbucket은 이번 실행에만 해당 YAML을 사용합니다. stdin에서 읽으려면 `-`를 쓰세요.

```bash
bb pipeline run --branch main --yaml build.yml
cat build.yml | bb pipeline run --branch main --custom test --yaml -
```

`--yaml`과 함께 `--tag`, `--commit`, `--pr`, `--variables`를 쓸 수 없습니다. CLI는 파이프라인 UUID, 빌드 번호, 상태만 출력합니다. Bitbucket은 실행 요청을 접수한 뒤에 YAML 구조를 검사합니다. 결과는 `bb pipeline get`으로 확인하세요.

#### 배포 이력 조회와 환경 관리

배포 1건을 조회하려면 `bb deployment get UUID`를 실행하세요. 환경을 지정할 때는 `bb deployment environment list`에서 확인한 UUID를 쓰세요. 두 목록 모두 기본값은 첫 페이지입니다. 전체 목록을 보려면 `--all`을 추가하세요.

```bash
bb deployment list -R acme/widgets --all --output json
bb deployment environment list -R acme/widgets
bb deployment environment get e5244b8e-4f92-4cf4-a184-ff2a8189a021 -R acme/widgets
bb deployment environment create --name Preview --type TEST -R acme/widgets
bb deployment environment update e5244b8e-4f92-4cf4-a184-ff2a8189a021 --input change.json -R acme/widgets
```

`--type`에는 `TEST`, `STAGING`, `PRODUCTION` 중 1개를 지정하세요. 환경을 변경하려면 요청에 쓸 JSON 객체 전체를 파일로 전달하세요. stdin에서 읽으려면 `--input -`를 쓰세요. HTTP 202는 Bitbucket이 요청을 접수했다는 뜻입니다. `bb deployment environment get`으로 반영 여부를 확인하세요.

환경을 삭제하려면 저장소를 직접 지정하세요. `--confirm WORKSPACE/REPO/UUID`에 같은 대상을 다시 입력하세요. CLI는 먼저 해당 환경을 조회합니다. 환경이 없으면 종료 코드 1로 끝납니다. 환경이 있으면 추가 확인 없이 DELETE 요청을 보냅니다.

[CHANGE-3517](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3517)에 따르면 관리자 권한이 부족한 쓰기 요청은 UTC 기준 2027년 1월 17~28일에 간헐적으로 HTTP 410을 받습니다. 1월 29일부터는 Bitbucket이 해당 요청을 항상 거부합니다. 다시 요청하기 전에 토큰 권한을 확인하세요.

#### 워크스페이스 코드 검색

`bb search code`는 워크스페이스에서 읽기 권한이 있는 저장소를 검색합니다. Bitbucket 저장소에서 `--workspace`를 생략하면 Git 원격 저장소 `origin`의 워크스페이스를 사용합니다. 같은 워크스페이스의 다른 저장소도 검색 대상에 포함됩니다.

```bash
bb search code "http client" --workspace acme --limit 10
bb search code logr --workspace acme --filters '{"attribute":"language","eq":"go"}' --all --output json
```

기본으로 첫 페이지의 파일을 최대 50개까지 표시합니다. 여러 페이지에서 최대 N개를 찾으려면 `--limit N`을 쓰세요. 모든 페이지를 조회하려면 `--all`을 쓰세요. 지원하는 필터는 `bb search code --help`에서 확인하세요.

#### 파일 커밋과 저장소 Downloads 업로드

`bb api`에 `--method POST`를 지정하세요. 로컬 파일마다 `--file`을 하나씩 쓰세요. 두 작업 모두 `write:repository:bitbucket` 권한이 필요합니다.

```bash
bb api repositories/acme/widgets/src --method POST --file docs/guide.md=guide.md --branch docs --message "Update guide"
bb api repositories/acme/widgets/downloads --method POST --file app.zip --file checksums.txt
```

- `/src`는 `원격경로=로컬경로`로 지정한 파일을 한 번에 커밋합니다. 원격 경로의 기준은 저장소 루트입니다. 원격 경로는 앞에 슬래시를 붙이지 말고 쓰세요. `--branch`를 생략하면 기본 브랜치에 커밋합니다. 없는 브랜치 이름을 지정하면 기본 브랜치에서 새 브랜치를 만듭니다. 같은 경로에 심볼릭 링크나 실행 파일이 있어도 일반 파일로 덮어씁니다.
- `/downloads`는 로컬 파일 이름으로 저장소의 Downloads에 파일을 올립니다. 이름이 같으면 기존 파일을 덮어씁니다. 파이프라인 아티팩트는 파이프라인 단계별로 따로 관리합니다.

디스크에 있는 일반 파일만 지정하세요. 업로드할 때는 `--input`과 `--paginate`를 생략하세요. HTTP 201 응답에 본문이 없으면 표준 출력에는 아무것도 출력하지 않습니다. `/src` 업로드는 새 커밋을 표준 오류에 표시합니다. 내용이 바뀌지 않은 파일을 올리면 빈 커밋이 생깁니다. 종료 코드를 확인하세요. 쓰기 요청이 실패하면 다시 보내기 전에 저장소에서 처리 결과를 확인하세요.

#### 워크스페이스 스니펫

`list`는 기본으로 첫 페이지만 보여 줍니다. 모든 페이지를 가져오려면 `--all`을 추가하세요. `get`(별칭 `view`)으로 파일 이름을 확인한 뒤 `file`로 저장하세요. JSON과 바이너리 파일도 원본 바이트 그대로 저장됩니다.

```bash
bb snippet list --workspace acme --role owner
bb snippet get B4 --workspace acme --output json --json-fields id,files
bb snippet file B4 src/data.json --workspace acme > data.json
```

새 스니펫은 기본으로 비공개입니다. 누구나 읽을 수 있도록 공개할 때만 `--public`을 쓰세요. `--file`을 반복하면 파일 여러 개를 올릴 수 있습니다. 파일 이름은 로컬 경로에서 디렉터리를 제외한 부분입니다. `update`(별칭 `edit`)는 `--public`이나 `--private`을 지정해야 공개 범위를 변경합니다.

```bash
bb snippet create --workspace acme --title "Notes" --file notes.txt --file out.log
bb snippet update B4 --workspace acme --file notes.txt --remove-file out.log
```

하위 디렉터리까지 올리려면 먼저 스니펫을 만드세요. `bb snippet get B4 --workspace acme --output json --json-fields links` 결과의 `links.clone`에서 Git URL을 찾아 저장소를 복제한 뒤, Git으로 파일을 커밋하고 푸시하세요.

`bb snippet delete B4 --workspace acme`는 확인을 요청하지 않고 스니펫 전체를 삭제합니다. 실행 전에 워크스페이스와 ID를 확인하세요. 파일 하나만 삭제하려면 `bb snippet update B4 --workspace acme --remove-file out.log`를 쓰세요.

### 4. 셸 자동완성 활성화

사용 중인 셸(`bash`, `zsh`, `fish`, `powershell`)에 맞는 자동완성 스크립트를 생성할 수 있습니다.

```bash
bb completion zsh
```

## 명령 개요

| 그룹 | 서브커맨드 |
|------|-----------|
| `bb auth` | `login`, `status`, `list`, `switch`, `logout` |
| `bb repo` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb repo fork` | `list`, `create` |
| `bb project` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb repo permission`, `bb project permission` | `list`, `get`, `set`, `remove` |
| `bb ssh-key`, `bb repo deploy-key` | `list`, `get` (`view`), `add`, `update` (`edit`), `delete` |
| `bb project deploy-key` | `list`, `get` (`view`), `add`, `delete` |
| `bb webhook` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb branch`, `bb tag` | `list`, `get` (`view`), `create`, `delete` |
| `bb search` | `code` |
| `bb snippet` | `list`, `get` (`view`), `file`, `create`, `update` (`edit`), `delete` |
| `bb pr` | `list`, `get`, `create`, `update`, `merge`, `merge-status`, `approve`, `unapprove`, `request-changes`, `remove-request-changes`, `decline`, `comment`, `comment-update`, `comment-delete`, `comment-resolve`, `comment-reopen`, `comments`, `diff`, `diffstat`, `statuses` (`checks`), `mergeability`, `activity` |
| `bb pr task` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb pr merge-queue` | `list`, `get`, `entry list`, `entry get`, `entry remove` |
| `bb pipeline` | `list`, `get`, `steps`, `log`, `run`, `stop` (`cancel`) |
| `bb pipeline step` | `get` (`view`), `test-report`, `test-cases`, `test-case-reasons`, `start` |
| `bb pipeline runner` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb deployment` | `list`, `get` (`view`), `environment` |
| `bb deployment environment` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb commit` | `list`, `get` (`view`), `diff`, `diffstat`, `patch`, `approve`, `unapprove`, `report list\|get\|put\|delete`, `status list\|get\|create\|update` |
| `bb commit comment` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb commit report annotation` | `list`, `get`, `put`, `bulk`, `delete` |
| `bb api` | Bitbucket Cloud raw API 엔드포인트 직접 호출 |
| `bb completion` | `bash`, `zsh`, `fish`, `powershell` |
| `bb version` | 빌드 정보 출력 |
| `bb skill` | 코딩 에이전트용 skill(Markdown) 출력. 설치된 `bb` 버전과 내용이 일치 |

> [!NOTE]
> - `bb pr list`는 기본적으로 열린 PR만 표시합니다. 여러 상태를 함께 조회하려면 `bb pr list --state MERGED --state SUPERSEDED`처럼 `--state`를 반복하세요. 모든 페이지를 조회하려면 `--all`을 추가하세요. `--q`만 쓰면 닫힌 PR도 검색합니다. 열린 PR만 조회하려면 `--state OPEN`을 함께 쓰세요.
> - 포크에서 PR을 만들 때는 `-R`로 대상 저장소를 지정하세요. 포크는 `--source-repo`로 지정합니다. `--source-repo`를 쓰면 대상 저장소를 반드시 지정해야 합니다. 초안으로 만들려면 `--draft`를 추가하세요. 리뷰어마다 `--reviewer <UUID>`를 한 번씩 쓰세요. 이 옵션을 생략하면 CLI는 리뷰어를 보내지 않습니다. Bitbucket이 기본 리뷰어를 추가한다고 가정하지 마세요. 기본 리뷰어는 `bb api repositories/<workspace>/<repo>/effective-default-reviewers --paginate`로 확인하세요. PR 작성자는 빼세요. Bitbucket은 작성자를 리뷰어로 지정한 요청을 거부합니다.
> - 소스 저장소, 소스 브랜치, 대상 브랜치가 모두 같은 열린 PR이 이미 있으면 `bb pr create`는 PR을 만들지 않습니다. 종료 코드 1을 반환하고 기존 PR의 ID와 URL을 표시합니다. 기존 PR의 제목, 설명, 브랜치는 `bb pr update <id>`로 수정하세요.
> - `bb pr merge --help`에서 `--strategy`에 쓸 수 있는 값을 확인하세요. 이 옵션을 생략하면 Bitbucket의 기본 병합 전략을 사용합니다.
> - `bb pr`에서 기존 PR ID는 위치 인자(`<id>`)나 `--id`로 넘길 수 있습니다. `bb pr comments 123`과 `bb pr comments --id 123`은 같게 동작합니다. `bb pipeline run`에서는 `--pr`을 쓰세요.
> - `bb pr`에서 `--id`는 PR ID입니다. 리뷰 작업은 `--task-id`로 지정하세요. 댓글은 `--comment-id`로 지정하세요.
> - `bb pr comment`에 `--path`만 추가하면 파일 전체에 댓글을 답니다. 변경 전 줄은 `--from`, 변경 후 줄은 `--to`로 지정하세요. 답글을 쓸 때는 위치 옵션을 빼고 `--parent`를 쓰세요.
> - 특정 파이프라인을 대상으로 하는 명령(`get`, `steps`, `step` 하위 명령, `log`, `stop`)은 위치 인자(빌드 번호 또는 `{uuid}`)나 `--build`/`--uuid`로 대상을 지정합니다.
> - 스크립트나 에이전트가 응답의 일부 필드만 필요하다면 `--output json`과 `--json-fields`를 함께 쓰세요.

## 자동화

표준 출력을 파싱하기 전에 종료 코드를 확인하세요. JSON을 지원하는 명령에는 `--output json`을 쓰세요. `bb api`는 응답의 콘텐츠 유형에 따라 출력 형식을 결정합니다. `--output`은 지원하지 않습니다.

| 종료 코드 | 의미 | 확인할 내용 |
|---|---|---|
| 0 | 성공 또는 요청 접수 | `pr merge`는 HTTP 200 응답에서 요청한 PR 번호와 `state: "MERGED"`를 확인해야 병합 완료로 처리합니다. HTTP 202이면 텍스트에 `Merge pending`이 표시됩니다. JSON에는 `state: "PENDING"`, 요청한 PR의 `id`, `status_url`이 표시됩니다. 링크가 없으면 `status_url`은 `null`입니다. 링크나 `bb pr get`으로 완료 여부를 확인하세요. 병합 요청을 다시 보내지 마세요. |
| 1 | 실행 오류 | 텍스트 모드에서는 표준 오류를 확인하세요. JSON 모드와 `bb api`에서는 표준 출력의 `error.code`와 `error.message`를 확인하세요. HTTP 오류에는 상태 코드가 표시됩니다. 오류 코드와 안전한 짧은 메시지가 있으면 함께 표시됩니다. CLI가 서버 메시지를 숨기면 그 사실을 알려 줍니다. 쓰기 요청이 완료되었을 수 있다는 오류가 나오면 다시 보내기 전에 결과를 확인하세요. 429이면 안내된 시간만큼 기다리세요. 쓰기 요청을 다시 보내기 전에 처리 결과를 확인하세요. |
| 2 | 인자 오류 | JSON을 요청했어도 표준 오류에 텍스트가 표시됩니다. 예를 들어 `auth switch`에는 `--profile <name>`이 필요합니다. |

`bb pr checks`는 커밋 상태를 조회합니다. 병합 검사 결과는 `bb pr mergeability`로 확인하세요. 종료 코드 0은 조회 성공을 뜻합니다. 검사에 실패해도 `blocking`이 `true`일 때만 해당 검사가 병합을 차단합니다. 목록이 비어 있거나 결과를 알 수 없으면 병합 가능 여부를 판단할 수 없습니다.

병합이 대기 중이면 `status_url` 경로의 마지막 부분을 `bb pr merge-status <id> --task-id <task_id>`에 전달하세요. 명령을 실행할 때마다 상태를 1번 조회합니다. Bitbucket은 알 수 없거나 만료된 작업에도 `PENDING`을 반환할 수 있습니다. 병합이 끝나면 `task_status`가 `SUCCESS`로 바뀝니다. `merge_result`에서 병합된 PR을 확인하세요. 병합이 실패하거나 조회가 실패하면 종료 코드는 1입니다. 다시 병합하기 전에 PR을 확인하세요.

병합 대기열을 쓰려면 Standard 또는 Premium 플랜과 Pipelines가 필요합니다. `bitbucket-pipelines.yml`에는 대기열 이름과 일치하는 `merge-queues` 정의가 필요합니다. `bb pr merge-queue list`로 대기열 UUID를 찾으세요. `bb pr merge-queue entry list --queue-uuid <UUID> --all`로 대기 중인 PR을 조회하세요. `entry remove <id> --queue-uuid <UUID>`로 대기열에서 PR을 빼도록 요청할 수 있습니다. HTTP 202는 제거 요청을 접수했다는 뜻입니다.

`repo delete`, `repo permission remove`, `project permission remove`, `ssh-key delete`, `repo deploy-key delete`, `project deploy-key delete`, `webhook delete`, `branch delete`, `tag delete`, `pr unapprove`, `pr remove-request-changes`, `pr comment-reopen`, `pr comment-delete`, `pr task delete`, `commit comment delete`, `commit unapprove`, `commit report delete`, `commit report annotation delete`, `snippet delete`는 HTTP 204에서만 성공합니다. 이때 JSON에 `ok: true`가 표시됩니다.

GET 요청에 `--all`, `--limit`, `api --paginate`를 쓸 때는 `--fields`를 생략하거나 제외 항목 없이 `next`를 포함하세요. GET 응답의 각 페이지에는 `values` 배열이 필요합니다. `bb search code`에 `--limit`이나 `--all`을 지정하면 POST 요청에 커서를 넣어 다음 페이지를 조회합니다. `bb api --paginate`는 입력 본문이 없는 GET만 지원합니다. 절대 URL, 다음 페이지 링크, 리디렉션 대상의 스킴·호스트·포트는 설정한 API 주소와 일치해야 합니다. `bb pipeline log`만 외부 로그 저장소로 가는 리디렉션을 따라갑니다. 이때 인증 정보는 보내지 않습니다.

`bb pr list --all`과 `bb pr activity <id> --all`은 첫 페이지에 50개를 요청합니다. `bb pr list --limit 51`은 다음 페이지에서 51번째 PR까지 가져올 수 있습니다. PR 목록과 PR 활동 엔드포인트에서 `bb api --paginate`는 URL에 페이지 크기를 지정하지 않으면 `pagelen=50`을 사용합니다.

```bash
bb pr list -R acme/widgets --all --fields values.id,next --output json
bb api repositories/acme/widgets/pullrequests --paginate --fields values.id,next
bb pr get 42 -R acme/widgets --output json
bb pr mergeability 42 -R acme/widgets --output json
bb pr merge-status 42 --task-id job-123 -R acme/widgets --output json
bb pr merge-queue list --target-branch main --all -R acme/widgets --output json
```

## 설정과 인증

설정 파일은 아래 순서대로 탐색합니다.

1. `BB_CONFIG_PATH`
2. `$XDG_CONFIG_HOME/bb/config.json`
3. `~/.config/bb/config.json`

홈 디렉터리는 3번째 경로에서만 필요합니다.

[개인 API 토큰](https://support.atlassian.com/bitbucket-cloud/docs/using-api-tokens/#Using-Bearer-authentication)은 Basic 인증과 Bearer 인증을 모두 지원합니다. 로그인할 때 사용자명을 지정하면 Basic 인증을 사용합니다.

| 토큰 | 인증 방식 | 로그인 설정 |
|------|----------|-------------|
| 개인 API 토큰 | Basic | `--username` 또는 `BITBUCKET_USERNAME`에 Atlassian 계정 이메일을 지정하세요. |
| 개인 API 토큰 또는 저장소, 프로젝트, 워크스페이스 액세스 토큰 | Bearer | `--username`을 생략하세요. `BITBUCKET_USERNAME` 환경변수도 해제하세요. |

> [!CAUTION]
> 새 프로필의 토큰은 기본적으로 설정 파일에 평문으로 저장됩니다. 본인 계정만 파일을 읽을 수 있도록 권한을 제한하세요. CI에서는 작업마다 별도의 `BB_CONFIG_PATH`를 지정하세요. `bb auth login`에 `BITBUCKET_TOKEN` 환경변수로 토큰을 전달하면 사용자 입력이 필요 없습니다.

macOS에서는 `--keychain`으로 토큰을 키체인에 저장할 수 있습니다. 기존 프로필을 이전하려면 같은 프로필 이름으로 다시 로그인하세요. 토큰은 표준 입력으로 전달하세요. 기존 인증 방식을 유지하려면 위 표에서 해당 방식의 로그인 설정을 따르세요.

```bash
printf '%s\n' "$BITBUCKET_TOKEN" | bb auth login --profile work --username "<email>" --keychain --with-token
bb auth status --profile work
```

상태 출력에서 `Token storage: macOS Keychain`을 확인하세요. 로그인에 성공하면 해당 프로필의 설정 파일에서 토큰을 키체인 참조로 교체합니다. 다른 프로필과 기존 백업은 그대로 유지됩니다. 자동 이전은 없습니다.

이후 같은 프로필로 로그인하면 키체인을 계속 사용합니다. 키체인을 사용할 수 없으면 명령이 실패합니다. 이때 토큰을 파일에 저장하지 않습니다. 파일 저장 방식으로 돌아가거나 API 기본 URL을 변경하려면 먼저 `bb auth logout --profile work`로 프로필과 키체인 항목을 삭제하세요. 그런 다음 원하는 설정으로 다시 로그인하세요.

토큰 발급 방법과 세부 권한은 Atlassian 공식 문서를 참고하세요.

- [Create an API token](https://support.atlassian.com/bitbucket-cloud/docs/create-an-api-token/)
- [API token permissions](https://support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/)

## 권한 가이드

읽기 전용으로 사용한다면 아래 기본 권한 세트를 권장합니다.

- `read:repository:bitbucket`
- `read:pullrequest:bitbucket`
- `read:pipeline:bitbucket`
- `read:user:bitbucket`
- `read:workspace:bitbucket`

스니펫 목록과 메타데이터를 조회하거나 파일을 내려받으려면 `read:snippet:bitbucket`을 추가하세요. 생성하거나 수정하려면 `write:snippet:bitbucket`도 필요합니다. 쓰기 권한에 읽기 권한이 포함되지 않습니다.

스니펫 전체를 삭제할 때만 `delete:snippet:bitbucket`을 추가하세요.

엔드포인트에서 요구하는 경우에만 쓰기 권한을 추가하세요. Atlassian 문서에 따르면 API 토큰으로 PR 댓글을 작성하거나 수정할 때 필요한 권한은 `read:pullrequest:bitbucket`입니다.

<details>
<summary>명령별 권한 매트릭스</summary>

| 명령 | 필요 권한 |
|------|-----------|
| `bb auth status --verify` | API 토큰은 `read:user:bitbucket`, OAuth는 `account` |
| `bb repo list/get`, `bb repo fork list` | `read:repository:bitbucket` |
| `bb repo create` | `admin:repository:bitbucket` |
| `bb repo update` | `read:repository:bitbucket`, `admin:repository:bitbucket` |
| `bb repo delete` | `read:repository:bitbucket`, `delete:repository:bitbucket` |
| `bb repo fork create` | `read:repository:bitbucket`, `write:repository:bitbucket` |
| `bb project list/get` | `read:project:bitbucket` |
| `bb project create/delete` | `admin:project:bitbucket` |
| `bb project update` | `read:project:bitbucket`, `admin:project:bitbucket` |
| `bb repo permission list/get` | `read:repository:bitbucket` |
| `bb repo permission set` | `admin:repository:bitbucket`, `write:permission:bitbucket`, 콜론이 없는 계정 ID에는 `read:repository:bitbucket` 추가 |
| `bb repo permission remove` | `admin:repository:bitbucket`, `delete:permission:bitbucket`, 콜론이 없는 계정 ID에는 `read:repository:bitbucket` 추가 |
| `bb project permission list/get` | `read:project:bitbucket` |
| `bb project permission set` | `admin:project:bitbucket`, `write:permission:bitbucket`, 콜론이 없는 계정 ID에는 `read:project:bitbucket` 추가 |
| `bb project permission remove` | `admin:project:bitbucket`, `delete:permission:bitbucket`, 콜론이 없는 계정 ID에는 `read:project:bitbucket` 추가 |
| `bb ssh-key list/get` | `read:ssh-key:bitbucket` |
| `bb ssh-key add/update` | `read:ssh-key:bitbucket`, `write:ssh-key:bitbucket` |
| `bb ssh-key delete` | `delete:ssh-key:bitbucket` |
| `bb repo deploy-key list/get` | `admin:repository:bitbucket` |
| `bb repo deploy-key add/update` | `admin:repository:bitbucket`, `write:ssh-key:bitbucket` |
| `bb repo deploy-key delete` | `admin:repository:bitbucket`, `delete:ssh-key:bitbucket` |
| `bb project deploy-key list/get` | `admin:project:bitbucket` |
| `bb project deploy-key add` | `admin:project:bitbucket`, `write:ssh-key:bitbucket` |
| `bb project deploy-key delete` | `admin:project:bitbucket`, `delete:ssh-key:bitbucket` |
| `bb webhook list/get` | `read:webhook:bitbucket` |
| `bb webhook create/update` | `read:webhook:bitbucket`, `write:webhook:bitbucket`, 구독할 이벤트의 읽기 범위 |
| `bb webhook delete` | `delete:webhook:bitbucket` |
| `bb branch list/get`, `bb tag list/get` | `read:repository:bitbucket` |
| `bb branch create`, `bb tag create` | `read:repository:bitbucket`, `write:repository:bitbucket` |
| `bb branch delete`, `bb tag delete` | `write:repository:bitbucket` |
| `bb search code` | `read:workspace:bitbucket`, `read:repository:bitbucket` |
| `bb snippet list/get/file` | `read:snippet` |
| `bb snippet create/update` | `read:snippet`, `write:snippet` |
| `bb snippet delete` | `delete:snippet` |
| `bb pr list/get/comments/diff/diffstat/statuses/activity` | `read:repository`, `read:pullrequest` |
| [`bb pr mergeability`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-mergeability-checks-get) | `read:pullrequest:bitbucket` |
| `bb pr merge-status`, `bb pr merge-queue entry list/get` | `read:pullrequest:bitbucket` |
| [`bb pr merge-queue list/get`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-merge-queues/) | `read:repository:bitbucket` |
| `bb pr merge-queue entry remove` | `write:pullrequest:bitbucket` |
| `bb pr create/update/merge/approve/unapprove/request-changes/remove-request-changes/decline` | `read:repository`, `read:pullrequest`, `write:pullrequest` |
| [`bb pr comment`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-post) | `read:pullrequest:bitbucket` |
| [`bb pr comment-update`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-put) | `read:pullrequest:bitbucket` |
| [`bb pr comment-delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-delete) | `read:pullrequest:bitbucket` |
| [`bb pr task list/get/create/update/delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-tasks-get) | `read:pullrequest:bitbucket` |
| `bb pr comment-resolve/comment-reopen` | `read:repository`, `read:pullrequest` |
| `bb pipeline list/get/steps/log` | `read:repository`, `read:pipeline` |
| `bb pipeline step get/test-report/test-cases/test-case-reasons` | `read:pipeline:bitbucket` |
| `bb pipeline step start` | `write:pipeline:bitbucket`. 빌드 번호를 쓰면 `read:pipeline:bitbucket`도 필요합니다. |
| `bb pipeline run/stop` | `read:repository`, `read:pipeline`, `write:pipeline` |
| `bb pipeline runner list/get` | `read:runner:bitbucket` |
| `bb pipeline runner create/update` | `read:runner:bitbucket`, `write:runner:bitbucket` |
| `bb pipeline runner delete` | `write:runner:bitbucket` |
| `bb deployment list/get`, `bb deployment environment list/get` | API 토큰은 `read:pipeline:bitbucket`, 액세스 토큰은 `pipeline` |
| `bb deployment environment create/update/delete` | API 토큰은 `admin:pipeline:bitbucket`, 액세스 토큰은 `repository:admin`. `delete`에는 위 조회 권한도 필요 |
| [`bb commit list/get/diff/diffstat/patch`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/) | `read:repository:bitbucket` |
| `bb commit report list/get/put/delete` | `read:repository` |
| [`bb commit report annotation list/get/put/bulk/delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-reports/) | `read:repository:bitbucket` |
| `bb commit status list/get/create/update` | `read:repository` |
| [`bb commit comment list/get/create/update/delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/) | `read:repository:bitbucket` |
| `bb commit approve` | `read:repository:bitbucket`, `write:repository:bitbucket` |
| `bb commit unapprove` | `write:repository:bitbucket`. 짧은 해시에는 `read:repository:bitbucket`도 필요 |
| `bb api` | 호출하는 엔드포인트에 따라 다름 |
| `bb completion`, `bb version`, `bb skill` | 필요 없음 |

</details>

## 개발자 문서

- [기술 명세서 (Technical spec)](docs/spec.md)
- [명령 계약 (Command contracts)](docs/command-contracts.md)
