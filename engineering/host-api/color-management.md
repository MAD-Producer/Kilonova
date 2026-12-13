# 会话色彩能力

`Session::snapshot()` 和 `snapshot_for_view()` 在 `capabilities.color_management` 返回协议版本 1。工程的输入解释、角色、工作空间及显示和输出选择仍由 `project.color_management` 保存。

| 字段 | 含义 |
| --- | --- |
| `native_target` | 加载器接受的当前系统和架构标识。没有对应目标时为 `null`。具备目标只能说明加载器认识这种包格式，实际准备状态取决于下方的 `prepared`。 |
| `unprepared_ocio` | 固定为 `reject`。缺少运行时或配置的受管工程会返回错误，打开失败或编辑被拒绝时，现有会话继续使用原工程。 |
| `working_precision` | 工程选择的工作通道精度。切换为非受管工程后可以继续使用 `float32`。 |
| `prepared` | 未安装原生程序时为 `null`。准备成功后包含已核验配置的 32 字节 `config_key`、`ocio_version` 和是否已准备不透明窗口变换的 `surface_program`。 |
| `display_surface` | 未挂接受管窗口时为 `null`。挂接后返回实际 wgpu 纹理格式 `format` 和 `transport=opaque_srgb8`。分离窗口后该字段清空，保留工程的变换程序。 |
| `os_display_profile`、`hdr_display` | 当前均为 `false`。窗口输出到 SDR 表面的结果无法证明操作系统应用了显示器配置或开启 HDR。 |
| `managed_video_input`、`high_bit_depth_video_decode` | 当前均为 `false`。16 位静态图片与浮点合成单独验收，视频解码器信息另见 `media_capabilities`。 |

## 验收和错误处理

- CM-01 目标识别和加载器共用同一个映射。测试覆盖四个桌面映射，另验证 Android、iOS 和未支持架构返回空值。移动端没有原生 OCIO 目标，也没有隐式改用其他色彩变换的路径。此处只验证能力声明，未在移动设备上运行。
- CM-02 快照只读取会话持有的程序与窗口状态。未准备的工程通过原有 `RuntimeNotPrepared` 返回错误。测试记录运行时清单查询次数，普通和指定视图快照都不得增加次数。
- CM-03 真正准备原生程序后，删除配置文件再读取快照。准备新配置失败后检查旧身份，显式关闭管理后检查身份清空且工作精度仍为 Float32。
- CM-04 窗口验收分别检查挂接前、挂接后、失败编辑、变换切换和撤销重做后的配置身份，以及分离后仅清空窗口状态。输出像素仍使用原生 CPU 参考和原容差。
- CM-05 未新增后台操作、日志或重试。宿主准备沿用既有在途状态、错误链和默认日志信道，快照中的空值属于正常状态。未改动面板，DESIGN §0.7 各项保留。系统显示管理、移动执行和高位深视频仍有待单独验证。

## 本地复验

Windows 上共通过 51 项不同测试。目标声明 1 项、宿主颜色管理 2 项、颜色准备 10 项、Vulkan 原生宿主 27 项，以及桌面原生回归 11 项。补充配置切换和撤销时的身份断言后，窗口用例又在 DX12 和 Vulkan 各通过一次，未重复计数。

首次单独链接窗口测试时，前一组仍在运行同名可执行文件，链接器返回 LNK1104。该次未运行用例。待前一组结束后串行验证两个后端。原始结果位于本地 `artifacts/issue-goal-current/color-managed-spatial/` 下的 `capabilities-*.txt`、`target-declaration.txt`、`noio-snapshot-count.txt` 和 `desktop-capability-final.txt`。
