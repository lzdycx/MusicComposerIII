# 旋律配和弦 v1（可选预设）

这是一个**可选的基础钢琴伴奏预设**，不是通用编曲要求。作品已有和声方案、需要独立伴奏节奏或其他配器时，直接编写声部即可，不必调用 `music_harmonize`。

适用范围：西方调性及自然调式的基础钢琴伴奏。调用 `music_harmonize`，先预览再保存。自动调性只是候选估计，关系大小调、旋律调式和自由节拍仍需要复核；不能用音集相同证明调式相同。

## 1.2 高音时值修复

显式 `repair_short_high_notes=true` 才启用。当前口径为MIDI84及以上、音长小于min(120ms,四分拍时长/4)的音；参考前后各6音中的正常音长中位数，最长补到一拍，且不越过下一真实起音或项目尾端。连续短高音也逐音保留。ID、音高、起音、力度完全不变，只有duration可能增加。

修复先于和声判断；补足的高音与其他音按同样时值/重音规则评分，不设“高音装饰”降权。当前dsh Agent可以将修复后的高音选作 harmony_anchors。返回 melody_timing_repairs 逐音列出旧/新秒音长与方法。它是符号时值编配推定，不代表原演奏的权威音长。

## 1.1 起音同步与模型计划

用户要求按曲目编配时，由当前dsh Agent读取旋律轮廓、时值、休止与乐句，选择 `harmony_anchors`（按顺序的旋律音符ID，首项为旋律首音），决定可变长的和声段。和弦按这些实际窗口重新选择，不强制循环，也不固定全曲每N小节切换。

`chord_span_bars` 仅是显式固定周期的可选项（0.5..4、步长0.5，支持1.5/2/3）；它保持从首音起算的理想周期并吸附附近起音，不累积相位漂移。自由演奏时严格等间隔与保留真实起音通常无法同时成立，因此周期模式容许有界吸附偏差，长休止跳过触发。该参数与模型锚点计划互斥。

生成轨只用真实旋律起音，保留原始秒精度。跨边界延音不充当新起音；窗口没有新旋律起音就不凭空重弹。`sustain`（默认）每段同刻发出和弦与低音，`pulse` 的和弦重弹也只落在实际旋律起音。返回 `attack_seconds`、`anchor_note_id` 和 `alignment.max_onset_error_ms`，起音一致性可由乐谱独立复核。

和声段的疏密由乐句功能和模型选择决定，伴奏在同一乐句内保持稳定节奏。规则层不把“均匀”误解成机械固定和弦循环。同步校验不代表听感验收。

## 可执行标准

- 用同一输出时间轴的音符与和声窗求真实重叠时值。小节首、次强拍、长音权重较高；短弱位经过音和邻音按前后旋律关系解释。
- 候选覆盖 major/minor/dorian/mixolydian/lydian/phrygian/locrian；按调式叠三度生成三和弦、七和弦与有证据的挂留和弦。tonal-minor 额外允许升导音的 V/V7/vii°，modal 不强制属到主。
- `bar` 每小节、`half` 半小节、`auto` 只有两半旋律证据带来足够改善才细分。伴奏重弹和转位不算新的和声。
- 逐窗适配分：真实重叠拍数 × 重音 × 有限力度权重。和弦音支持，无法解释的音及半音冲突减分。七音或三音缺少旋律证据时减少七和弦优先级，避免为短邻音过度配复杂和弦。
- 用 Viterbi 路径兼顾相邻和弦、共同音和风格功能连接。功能转移仅软偏好，不能覆盖明显旋律冲突；不强制首尾主和弦。不自动给每四小节套终止式。
- 钢琴中区枚举转位，减少内声部位移和超过七半音的大跳；低音放在更低音区并与中区留间距。此版本按钢琴伴奏/听辨设计，未执行严格双手指法验收。
- 返回分段和弦、覆盖率、启发式置信度、前三候选、非和弦音解释、音高配置和警告。`dominant-tonic` 只描述和弦连接，不自动宣称 PAC/IAC。
- 原旋律默认保留；`upper` 显式对复调钢琴做最高起音缩编，可能误选装饰音。absolute 乐谱保持秒时值，不强制量化；拍点按给定 BPM 从0起算。
- 默认预览不落库；保存必须指定项目、当前基线版本及唯一命令ID。新版本继承来源，音频转录仍为 needs_review / not_evaluated。

评分权重、阈值和音区是可回归验证的工程初值，不是教材规定的唯一正确标准。此版本不声称覆盖爵士九/十一/十三和弦、自动转调、复杂调式混用或严格古典四部写作。经过/邻音的规则相对可靠，挂留/先现等跨和弦解释只应在证据充分时输出。

## 资料与采用口径

检索日期 2026-10-29；研究实际读取16篇正文，以下为核心来源，独立归纳概念，未复制谱例或插图。

1. [Iowa State 11.1：旋律配和弦](https://iastate.pressbooks.pub/comprehensivemusicianship/chapter/11-1-introduction-to-harmonizing-a-melody-tutorial/)：调性、候选、乐句、外声部与内声部。
2. [Iowa State 11.5：含非和弦音的旋律](https://iastate.pressbooks.pub/comprehensivemusicianship/chapter/11-5-harmonizing-a-melody-with-non-chord-tones-tutorial/)：和声节奏与旋律动作共同判断NCT。
3. [Open Music Theory：装饰音](https://viva.pressbooks.pub/openmusictheory/chapter/embellishing-tones/)：经过、邻接、倚音、逸音、延留与先现的上下文区别。
4. [Iowa State：和声节奏](https://iastate.pressbooks.pub/comprehensivemusicianship/chapter/6-4-harmonic-rhythm-tutorial/)：和声速率与伴奏节奏区别。
5. [Minnesota State：两种配和声方式](https://minnstate.pressbooks.pub/firstyearmusictheory/chapter/macro-analysis-for-harmonic-progessions/)：chorale 与 folk 的和声节奏不同。
6. [OMT：和声、终止与乐句](https://viva.pressbooks.pub/openmusictheory/chapter/intro-to-harmony/)：T/PD/D、PAC/IAC/HC 条件。
7. [Macalester：功能与终止](https://pressbooks.macalester.digital/multimodalmusicianship/chapter/harmonic-function-cadences/)：vi 功能与终止定义存在教材口径差异，故不把 iii/vi 禁用或固定功能当硬规则。
8. [OMT：属七与收束](https://viva.pressbooks.pub/openmusictheory/chapter/strengthening-endings-with-v7/)：功能小调升导音、七音解决和省五度。
9. [Iowa State：声部连接](https://iastate.pressbooks.pub/comprehensivemusicianship/chapter/10-1-chord-voicing-and-voice-leading-general-principles-tutorial/)：共同音、位移、距离与古典风格限制。
10. [OMT：自然调式](https://viva.pressbooks.pub/openmusictheory/chapter/diatonic-modes/)：调式音集、色彩音与中心。
11. [OMT：调式进行](https://viva.pressbooks.pub/openmusictheory/chapter/modal-schemas/)：Dorian i–IV、Mixolydian I–♭VII；适用于相关流行语汇，不代表所有音乐。
12. [OMT：键盘式连接](https://viva.pressbooks.pub/openmusictheorycopy/chapter/melodic-keyboard-style-voice-leading/) 与 [通奏低音写作](https://viva.pressbooks.pub/openmusictheorycopy/chapter/composing-in-basso-continuo-style/)：严格键盘右手总跨度与SATB相邻声部间距不能混淆。

听感验收由用户试听完成。符号、覆盖率、测试通过和工程检查均不能代替听感。
