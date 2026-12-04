# 来源账本：权威性、实际阅读范围与使用边界

检索与整理日期：2026-09-21。为重写第二版指南，检索范围覆盖音乐教育、电子舞曲制作、鼓机律动、合成器实现和音频测量；最终采用下列 24 项公开资料。计数单位是独立课程页面、章节、文章、访谈、手册主题或标准条目，不是 24 所机构，也不是 24 本完整教材。

## 怎样判断来源

- **教学资料**：Berklee 的课程范围、大学开放乐理教材、Ableton 的创作教材。适合建立概念与工作方法；付费课程大纲不能冒充完整课程内容。
- **实践资料**：Roger Linn、Hannes Bieger 的访谈，Attack 与 Native Instruments 的制作教程。具有技术或实践背景，但实例和个人意见不是普适定律。
- **技术依据**：Ableton、Sonic Pi 官方手册与本地源码，ITU 标准目录。用于核实功能、单位与标准状态，不能证明音乐悦耳。

尽量以原始发布者和可读正文为依据，不以搜索摘要、转载或社群投票替代原文。本次没有完整观看文章所嵌视频、试听所有示例音频或进入付费课程；未读取的内容不作为证据。商业网站中的产品推广、AI 助手和购买建议不纳入项目依赖。

下列“采用”是简要归纳；详细章节中的原创网格、音符表、结构模板和参数练习属于项目设计，不声称原作者给出了这些数值。资料可靠不代表按其步骤就一定能创作出用户喜欢的音乐。

## 课程、律动与制作实例

<a id="s01"></a>
### S01 · Berklee Online：Composing and Producing Electronic Music 1

- 作者：课程作者 Loudon Stearns；发布者 Berklee Online。
- [原始课程页面](https://online.berklee.edu/courses/composing-and-producing-electronic-music-1)
- 实际阅读：公开课程介绍与课程大纲，包括风格研究、节奏、和声、低音 riff、hook、合成、能量和自动化相关条目。
- 采用：电子音乐创作应结合作曲、声音设计与编排，不能只训练音阶和旋律。用于 01、02、07。
- 边界：未读取付费课件或观看完整课程；不据此归因具体音符、参数或固定曲式。

<a id="s02"></a>
### S02 · Greg Scarth 访谈 Roger Linn：Swing、Groove 与 MPC Timing

- 发布者：Attack Magazine；2013-07-02。
- [Roger Linn On Swing, Groove & The Magic Of The MPC’s Timing](https://www.attackmagazine.com/features/interview/roger-linn-swing-groove-magic-mpc-timing/)
- 实际阅读：访谈第一页中关于成对十六分位置、swing 比例与力度的问答。
- 采用：区分有结构的 swing 与随机时间扰动；用于 06 的概念解释，毫秒和 tick 换算为项目自行推导。
- 边界：Linn 对律动的看法是专家经验，不是所有音乐风格的实验定律；不同软件百分比定义可能不同。

<a id="s03"></a>
### S03 · Ableton Live 12 Reference Manual：Using Grooves

- 发布者：Ableton，官方产品手册。
- [Using Grooves](https://www.ableton.com/en/manual/using-grooves/)
- 实际阅读：Groove 参数及应用方式相关正文，包括 Base、Quantize、Timing、Random、Velocity。
- 采用：时间、力度和随机化应分别理解与控制；用于 06。
- 边界：说明的是 Live 的功能，不代表 Sonic Pi 存在同名 groove 引擎；本项目需自行实现所选关系。

<a id="s04"></a>
### S04 · Attack Magazine：90’s House

- 发布者：Attack 编辑部，Beat Dissected；2019-05-15。
- [90’s House](https://www.attackmagazine.com/technique/beat-dissected/90s-house/)
- 实际阅读：六步鼓组制作正文与网格说明。
- 采用：稳定底鼓、反拍帽镲、backbeat、弱音及发声长度共同建立具体律动；用于 03、06。
- 边界：这是一个 90 年代 House 风格实例，不是所有 House 的定义。本指南没有复制其采样、音频或完整网格。

<a id="s05"></a>
### S05 · Attack Magazine：Progressive Techno

- 发布者：Attack 编辑部，Beat Dissected；2019-10-25。
- [Progressive Techno](https://www.attackmagazine.com/technique/beat-dissected/progressive-techno/)
- 实际阅读：七步制作正文，包括鼓、打击、低音节奏及包络说明。
- 采用：保留底鼓锚点，对其他层有选择地施加 swing，管理低音尾音；用于 06。
- 边界：文章的标签、速度和参数仅属于该实例；DAW 中的 sidechain 路径不能原样假定存在于 Sonic Pi。

<a id="s06"></a>
### S06 · Native Instruments：House Music 101

- 发布者：Native Instruments 官方制作博客。
- [House music 101](https://blog.native-instruments.com/house-music-101/)
- 实际阅读：风格与鼓组介绍、编排章节，特别是引子及材料进入方式。
- 采用：区分核心律动、主题进入与 DJ 衔接需求；用于 03。
- 边界：速度区间与范例不覆盖全部子风格；插件推广和母带助手建议不纳入本项目。

<a id="s07"></a>
### S07 · Native Instruments：How to Make a Progressive House Track

- 发布者：Native Instruments 官方制作博客。
- [How to make a progressive house track](https://blog.native-instruments.com/progressive-house/)
- 实际阅读：低音到编排相关章节，包括声音配合、对比与返回。
- 采用：低音服务底鼓，段落通过关系变化建立期待和释放；用于 03、08。
- 边界：这是该教程选择的 progressive house 实例，不把其 build/drop 写法外推至整个流派；不使用其商业自动助手。

<a id="s08"></a>
### S08 · Native Instruments：How to Make Techno

- 发布者：Native Instruments 官方制作博客。
- [How to make techno](https://blog.native-instruments.com/how-to-make-techno/)
- 实际阅读：鼓、低音、空间层与编排正文。
- 采用：从短循环与少量材料建立织体，按目的发展；用于 03、06。
- 边界：文章的声音与速度建议不是 Techno 的硬边界，clap、pad 和长 build 也不是必备配件。

<a id="s09"></a>
### S09 · Native Instruments 访谈 Hannes Bieger：Drum Processing in Melodic Techno

- 受访者：制作人 Hannes Bieger；发布者 Native Instruments；2025-01-31。
- [Drum processing in melodic techno with Hannes Bieger](https://blog.native-instruments.com/hannes-bieger/)
- 实际阅读：正文中鼓的调音、尾音、多重触发与演出经验相关问答。
- 采用：注意鼓与低音的有音高部分、尾部和重叠；用于 01、06、08。
- 边界：这是个人制作经验；不能推出所有鼓必须有明确主音，或只有其制作方法有效。

## 创作方法与乐理

以下 S10–S17 来自 Dennis DeSantis 著、Ableton 发布的 Making Music: 74 Creative Strategies for Electronic Music Producers 的公开网页章节。本次实际读取这些章节正文，不宣称读完付费实体书或整本 PDF。方法是创作策略，彼此可供选择，不是必须同时执行的规则。

<a id="s10"></a>
### S10 · Active Listening

- [原文](https://makingmusic.ableton.com/active-listening)
- 阅读范围：该公开章节正文。
- 采用：分次关注声音、节奏、和声、旋律和结构；用于 04。未实际听过的参考不填写听觉观察。

<a id="s11"></a>
### S11 · Catalog of Attributes

- [原文](https://makingmusic.ableton.com/catalog-of-attributes)
- 阅读范围：该公开章节正文。
- 采用：从参考提取可描述的属性，再转成自己的设计；用于 04。不能借此复制现成乐段或伪造独创性。

<a id="s12"></a>
### S12 · Parallel Harmony

- [原文](https://makingmusic.ableton.com/parallel-harmony)
- 阅读范围：该公开章节正文，包括电子音乐中的平行和弦语境。
- 采用：固定和弦形状平移是独立的声音选择；用于 01、02。不是所有和弦都必须平移，也不授权使用未许可采样。

<a id="s13"></a>
### S13 · Unique Events

- [原文](https://makingmusic.ableton.com/unique-events)
- 阅读范围：该公开章节正文。
- 采用：稀少的一次性事件可以改变注意力和记忆；用于 02。不是每个乐句都强制插入异常。

<a id="s14"></a>
### S14 · Arranging as a Subtractive Process

- [原文](https://makingmusic.ableton.com/arranging-as-a-subtractive-process)
- 阅读范围：该公开章节正文。
- 采用：由完整材料减去声部，形成编排草图；用于 03。需要随后重新检查段落目的，不能机械减轨后宣布完成。

<a id="s15"></a>
### S15 · Dramatic Arc

- [原文](https://makingmusic.ableton.com/dramatic-arc)
- 阅读范围：该公开章节正文，包含对 minimal techno 与 dub 等情境的例外提醒。
- 采用：戏剧弧线取决于音乐目的，不是所有舞曲都必须强起伏；用于 03。

<a id="s16"></a>
### S16 · Creating Melodies 1: Contour

- [原文](https://makingmusic.ableton.com/creating-melodies-1-contour)
- 阅读范围：该公开章节正文。
- 采用：用方向、步进、跳进和高点思考旋律；用于 02。不可把旋律平滑度当作琶音或机械音序的统一评分准则。

<a id="s17"></a>
### S17 · Creating Variation 2: Mutation Over Generations

- [原文](https://makingmusic.ableton.com/creating-variation-2-mutation-over-generations)
- 阅读范围：该公开章节正文。
- 采用：通过连续而有控制的改变发展材料；用于 02。项目提出单变量 A/B 是为了定位效果，不是禁止大胆改写。

<a id="s18"></a>
### S18 · Ableton Learning Music：Modes

- 发布者：Ableton，公开交互式入门教材。
- [Modes](https://learningmusic.ableton.com/advanced-topics/modes.html)
- 实际阅读：调式解释及音程结构正文。
- 采用：核对自然调式的材料与相互关系；用于 01。没有据此给每种调式指定唯一情绪。

<a id="s19"></a>
### S19 · Robert Hutchinson：Minor Scales

- 作者：Robert Hutchinson，University of Puget Sound；教材 Music Theory for the 21st-Century Classroom。
- [3.1 Minor Scales](https://musictheory.pugetsound.edu/mt21c/MinorScales.html)
- 实际阅读：自然、和声、旋律小调相关定义与音阶说明。
- 采用：区分小调材料及语境；用于 01。传统旋律小调上下行说明不是现代音序编写的强制规则。

<a id="s20"></a>
### S20 · Robert Hutchinson：Introduction to Non-Chord Tones

- 作者与机构同 S19。
- [10.1 Introduction to Non-Chord Tones](https://musictheory.pugetsound.edu/mt21c/NonChordTonesIntroduction.html)
- 实际阅读：非和弦音定义、进入／离开方式及分类表。
- 采用：分析张力、装饰与解决，而非只检查是否属于和弦；用于 02。传统分析类别不能代替全部电子音乐审美。

<a id="s21"></a>
### S21 · Robert Hutchinson：Harmonic Rhythm

- 作者与机构同 S19。
- [9.2 Harmonic Rhythm](https://musictheory.pugetsound.edu/mt21c/HarmonicRhythm.html)
- 实际阅读：和声节奏定义与变化速度说明。
- 采用：区分和弦变化速度和声音触发速度；用于 02。没有规定每几拍必须换和弦。

## 混音、测量与代码实现

<a id="s22"></a>
### S22 · Nick Messitte / iZotope：How to Use Reference Tracks When Mixing

- 作者：Nick Messitte；发布者 iZotope；2022-04-27。
- [How to Use Reference Tracks When Mixing](https://www.izotope.com/community/blog/13-tips-for-using-references-while-mixing)
- 实际阅读：正文中参考选择、响度匹配与分项比较等内容。
- 采用：比较相近段落并避免响度偏差；用于 04、08。
- 边界：不照搬监听声压数值，不需要购买软件，也不引入 Ozone 或学习式母带助手。

<a id="s23"></a>
### S23 · ITU-R BS.1770

- 发布者：国际电信联盟 ITU。
- [Algorithms to measure audio programme loudness and true-peak audio level](https://www.itu.int/rec/R-REC-BS.1770)
- 实际阅读：官方标准目录、名称、用途与版本状态；当前列示 BS.1770-5，2023 年 11 月。
- 采用：说明响度与真峰值测量的标准背景；用于 08。
- 边界：未阅读或复现完整规范算法；该标准不规定舞曲必须是 −14 LUFS，也不保证审美质量。

<a id="s24"></a>
### S24 · Sonic Pi 官方教程与安装版源码

- 发布者：Sonic Pi 项目；本地版本 5.0.0。
- [官方教程](https://sonic-pi.net/tutorial.html)
- 实际阅读：在线 2.4 Durations with Envelopes；本地 7.2 Controlling FX、7.3 Sliding Parameters，以及 synthinfo.rb 的 FM 与 FXCompressor 定义。文件位置见 [09](09-sonic-pi-translation.md)。
- 采用：区分包络时长与电平、核实 control／slide 及压缩器公开参数；用于 07、09。
- 边界：只对已核查版本与参数作结论，不声称阅读全部源码或已经实现新功能。工作台 schema、builder 与渲染限制另依据本地项目代码。

## 搜索到但未作为已读证据的资料

为避免把搜索广度包装成阅读深度，保留以下访问限制：

- [Sound On Sound：Mixing Bass](https://www.soundonsound.com/techniques/mixing-bass)：正文访问返回 403，未作为本指南具体规则的证据。
- [Sound On Sound：Synthesizing Drums: The Bass Drum](https://www.soundonsound.com/techniques/synthesizing-drums-bass-drum)：检索到索引，但正文未成功读取，不根据搜索片段复述整篇教学。
- [Berklee 电子音乐制作与声音设计手册 PDF](https://assets.online.berklee.edu/handbooks/berklee-online-electronic-music-production-and-sound-design-handbook.pdf)：读取受文件大小／工具访问限制；未列为已读教材。
- [Making Music 全书 PDF](https://cdn-resources.ableton.com/resources/uploads/makingmusic/MakingMusic_DennisDeSantis.pdf)：未成功读取；本指南只使用上列实际可读的公开章节。
- Ableton Learning Synths 部分交互页面只获得脚本页面外壳，未把它算作已读教程；包络实现转以 Sonic Pi 文档和源码核查。

本次没有使用盗版教材、整章复制、搜索摘要拼接或“排行榜”替代来源。今后补充其他舞曲子风格时，应另查相应创作者与专业资料，而不是将本版的 House／Techno 重点外推至所有电子音乐。
